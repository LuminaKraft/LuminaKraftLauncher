//! VirusTotal checks for files dropped when creating a modpack.
//!
//! The API key is the user's own and lives in the OS credential store (`secure_store`,
//! key `virustotal_key`); it is read here and never sent to the webview or logged.
//! Flow: the frontend hashes the file (SHA-256) and calls `vt_lookup`; only when VirusTotal
//! does not know the hash it calls `vt_upload` and then `vt_poll` until the analysis ends.
//! Errors are short codes the UI translates: VT_NO_KEY, VT_INVALID_KEY, VT_RATE_LIMIT,
//! VT_TOO_LARGE, VT_NETWORK, VT_ERROR.

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://www.virustotal.com/api/v3";
pub const KEY_NAME: &str = "virustotal_key";
/// Direct upload limit of `POST /files`; bigger files go to a one-use URL from `GET /files/upload_url`
const DIRECT_UPLOAD_BYTES: usize = 32 * 1024 * 1024;
/// Hard limit of the API
const MAX_UPLOAD_BYTES: usize = 650 * 1024 * 1024;
/// This many engines flagging a file as malicious blocks it in protected mode
const MALICIOUS_BLOCK_AT: u64 = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VtResult {
    /// "notFound" | "pending" | "clean" | "suspicious" | "malicious"
    pub status: String,
    pub malicious: u64,
    pub suspicious: u64,
    /// Analysis id when a file was uploaded and the report is not ready yet
    pub analysis_id: Option<String>,
}

fn result(status: &str, malicious: u64, suspicious: u64, analysis_id: Option<String>) -> VtResult {
    VtResult { status: status.to_string(), malicious, suspicious, analysis_id }
}

/// clean < suspicious < malicious, from the engine counts of a finished report
fn classify(malicious: u64, suspicious: u64) -> &'static str {
    if malicious >= MALICIOUS_BLOCK_AT {
        "malicious"
    } else if malicious > 0 || suspicious > 0 {
        "suspicious"
    } else {
        "clean"
    }
}

fn stats_of(stats: &Value) -> (u64, u64) {
    (
        stats.get("malicious").and_then(Value::as_u64).unwrap_or(0),
        stats.get("suspicious").and_then(Value::as_u64).unwrap_or(0),
    )
}

/// Report of `GET /files/{hash}`
fn parse_file_report(body: &Value) -> Option<VtResult> {
    let stats = body.pointer("/data/attributes/last_analysis_stats")?;
    let (m, s) = stats_of(stats);
    // A file nobody analysed yet has all-zero stats and no results
    let analysed = stats.as_object().map(|o| o.values().filter_map(Value::as_u64).sum::<u64>() > 0).unwrap_or(false);
    if !analysed {
        return Some(result("pending", 0, 0, None));
    }
    Some(result(classify(m, s), m, s, None))
}

/// Report of `GET /analyses/{id}`
fn parse_analysis(body: &Value, id: &str) -> Option<VtResult> {
    let status = body.pointer("/data/attributes/status")?.as_str()?;
    if status != "completed" {
        return Some(result("pending", 0, 0, Some(id.to_string())));
    }
    let (m, s) = stats_of(body.pointer("/data/attributes/stats")?);
    Some(result(classify(m, s), m, s, None))
}

/// The upload URL must be https on virustotal.com before the API key is sent to it
fn is_virustotal_url(u: &str) -> bool {
    match reqwest::Url::parse(u) {
        Ok(url) => url.scheme() == "https" && url.host_str().is_some_and(|h| h == "virustotal.com" || h.ends_with(".virustotal.com")),
        Err(_) => false,
    }
}

fn valid_hash(h: &str) -> bool {
    h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '=')
}

fn api_key() -> Result<String, String> {
    match crate::secure_store::read_secret(KEY_NAME) {
        Ok(Some(k)) if !k.trim().is_empty() => Ok(k.trim().to_string()),
        _ => Err("VT_NO_KEY".to_string()),
    }
}

fn client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|_| "VT_ERROR".to_string())
}

fn status_error(code: u16) -> String {
    match code {
        401 | 403 => "VT_INVALID_KEY",
        413 => "VT_TOO_LARGE",
        429 => "VT_RATE_LIMIT",
        _ => "VT_ERROR",
    }
    .to_string()
}

async fn get_json(url: &str) -> Result<Option<Value>, String> {
    let resp = client(60)?
        .get(url)
        .header("x-apikey", api_key()?)
        .send()
        .await
        .map_err(|_| "VT_NETWORK".to_string())?;
    let code = resp.status().as_u16();
    if code == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(status_error(code));
    }
    resp.json::<Value>().await.map(Some).map_err(|_| "VT_ERROR".to_string())
}

/// Whether a key is saved. The key itself never goes back to the webview.
#[tauri::command]
pub async fn vt_has_key() -> bool {
    tokio::task::spawn_blocking(|| api_key().is_ok()).await.unwrap_or(false)
}

/// Look a SHA-256 up. `notFound` means the file has to be uploaded.
#[tauri::command]
pub async fn vt_lookup(sha256: String) -> Result<VtResult, String> {
    if !valid_hash(&sha256) {
        return Err("VT_ERROR".to_string());
    }
    match get_json(&format!("{}/files/{}", API, sha256.to_ascii_lowercase())).await? {
        None => Ok(result("notFound", 0, 0, None)),
        Some(body) => parse_file_report(&body).ok_or_else(|| "VT_ERROR".to_string()),
    }
}

/// Upload a file (raw request body, up to 32 MB). Returns a `pending` result with the analysis id.
#[tauri::command]
pub async fn vt_upload(request: tauri::ipc::Request<'_>) -> Result<VtResult, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("VT_ERROR".to_string());
    };
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err("VT_TOO_LARGE".to_string());
    }
    // Big files: ask for a one-use upload URL first
    let url = if bytes.len() > DIRECT_UPLOAD_BYTES {
        let body = get_json(&format!("{}/files/upload_url", API)).await?.ok_or_else(|| "VT_ERROR".to_string())?;
        let u = body.get("data").and_then(Value::as_str).ok_or_else(|| "VT_ERROR".to_string())?;
        if !is_virustotal_url(u) {
            return Err("VT_ERROR".to_string()); // never send the key anywhere else
        }
        u.to_string()
    } else {
        format!("{}/files", API)
    };

    let boundary = "----lkvtboundary7f3a9c";
    let mut body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"upload.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n",
        b = boundary
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let resp = client(900)?
        .post(url)
        .header("x-apikey", api_key()?)
        .header("content-type", format!("multipart/form-data; boundary={}", boundary))
        .body(body)
        .send()
        .await
        .map_err(|_| "VT_NETWORK".to_string())?;
    if !resp.status().is_success() {
        return Err(status_error(resp.status().as_u16()));
    }
    let json: Value = resp.json().await.map_err(|_| "VT_ERROR".to_string())?;
    let id = json.pointer("/data/id").and_then(Value::as_str).ok_or_else(|| "VT_ERROR".to_string())?;
    Ok(result("pending", 0, 0, Some(id.to_string())))
}

/// Progress of an uploaded file's analysis
#[tauri::command]
pub async fn vt_poll(analysis_id: String) -> Result<VtResult, String> {
    if !valid_id(&analysis_id) {
        return Err("VT_ERROR".to_string());
    }
    match get_json(&format!("{}/analyses/{}", API, analysis_id)).await? {
        None => Err("VT_ERROR".to_string()),
        Some(body) => parse_analysis(&body, &analysis_id).ok_or_else(|| "VT_ERROR".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_by_engine_counts() {
        assert_eq!(classify(0, 0), "clean");
        assert_eq!(classify(0, 2), "suspicious");
        assert_eq!(classify(1, 0), "suspicious");
        assert_eq!(classify(2, 5), "suspicious");
        assert_eq!(classify(3, 0), "malicious");
        assert_eq!(classify(40, 1), "malicious");
    }

    #[test]
    fn file_report_distinguishes_unanalysed_and_analysed() {
        let none = json!({"data":{"attributes":{"last_analysis_stats":{"malicious":0,"suspicious":0,"harmless":0,"undetected":0}}}});
        assert_eq!(parse_file_report(&none).unwrap().status, "pending");
        let clean = json!({"data":{"attributes":{"last_analysis_stats":{"malicious":0,"suspicious":0,"harmless":60,"undetected":10}}}});
        assert_eq!(parse_file_report(&clean).unwrap().status, "clean");
        let bad = json!({"data":{"attributes":{"last_analysis_stats":{"malicious":12,"suspicious":0,"harmless":50}}}});
        let r = parse_file_report(&bad).unwrap();
        assert_eq!((r.status.as_str(), r.malicious), ("malicious", 12));
        assert!(parse_file_report(&json!({})).is_none());
    }

    #[test]
    fn analysis_is_pending_until_completed() {
        let queued = json!({"data":{"attributes":{"status":"queued"}}});
        let r = parse_analysis(&queued, "abc").unwrap();
        assert_eq!((r.status.as_str(), r.analysis_id.as_deref()), ("pending", Some("abc")));
        let done = json!({"data":{"attributes":{"status":"completed","stats":{"malicious":0,"suspicious":1}}}});
        assert_eq!(parse_analysis(&done, "abc").unwrap().status, "suspicious");
    }

    #[test]
    fn only_virustotal_https_upload_urls_are_trusted() {
        assert!(is_virustotal_url("https://www.virustotal.com/_ah/upload/abc"));
        assert!(!is_virustotal_url("http://www.virustotal.com/x"));
        assert!(!is_virustotal_url("https://virustotal.com.evil.io/x"));
        assert!(!is_virustotal_url("https://evilvirustotal.com/x"));
        assert!(!is_virustotal_url("nope"));
    }

    #[test]
    fn validates_hash_and_id_and_maps_http_errors() {
        assert!(valid_hash(&"a".repeat(64)) && !valid_hash("abc") && !valid_hash(&"g".repeat(64)));
        assert!(valid_id("YWJj-_=") && !valid_id("a/b") && !valid_id(""));
        assert_eq!(status_error(401), "VT_INVALID_KEY");
        assert_eq!(status_error(429), "VT_RATE_LIMIT");
        assert_eq!(status_error(413), "VT_TOO_LARGE");
        assert_eq!(status_error(500), "VT_ERROR");
    }
}
