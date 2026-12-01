//! "Share log": uploads an instance's latest.log to mclo.gs and returns the public link,
//! so a player can paste it in the Discord support channel.
//!
//! Before a log leaves the computer (uploaded or copied) it goes through `redact`, which
//! hides session tokens (Minecraft, Microsoft, Xbox), IP addresses, emails and the OS user
//! folder. Redaction always happens here in Rust, never in the frontend.

use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};

use crate::{filesystem, validate_modpack_id};

const MCLOGS_API: &str = "https://api.mclo.gs/1/log";

#[derive(Deserialize)]
struct MclogsResponse {
    success: bool,
    url: Option<String>,
    error: Option<String>,
}

/// How many things of each kind were hidden, shown to the player before sharing
#[derive(Serialize, Default, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct RedactionCounts {
    pub tokens: u32,
    pub ips: u32,
    pub emails: u32,
    pub paths: u32,
}

const TOKEN: &str = "[REDACTED_TOKEN]";
const IP: &str = "[REDACTED_IP]";
const EMAIL: &str = "[REDACTED_EMAIL]";
const USER: &str = "[REDACTED_USER]";

/// Replaces the user's home folder (it contains their OS account name) in every path.
/// Production code uses `redact`, which runs this first and also counts the hits.
#[cfg(test)]
fn redact_home(log: &str, home: Option<&str>) -> String {
    redact_home_counted(log, home).0
}

fn redact_home_counted(log: &str, home: Option<&str>) -> (String, u32) {
    let Some(home) = home.filter(|h| h.len() > 3) else { return (log.to_string(), 0) };
    let mut count = log.matches(home).count();
    let mut out = log.replace(home, "~");
    // Java often prints Windows paths with forward slashes too
    let forward = home.replace('\\', "/");
    if forward != home {
        count += out.matches(forward.as_str()).count();
        out = out.replace(&forward, "~");
    }
    (out, count as u32)
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid redaction regex")
}

// Other users' folders. Windows names may contain spaces, so a name followed by a
// separator can have them; a name at the end of a path stops at the first space/comma.
static WINDOWS_USER_PATH: Lazy<Regex> = Lazy::new(|| re(
    r#"(?i)(?-u:\b)([a-z]:(?:\\\\|\\|/)users(?:\\\\|\\|/))(?:([^\\/\r\n"'<>|:*?]+)(\\\\|\\|/)|([^\\/\s"'<>|:*?,;]+))"#,
));
static UNIX_USER_PATH: Lazy<Regex> = Lazy::new(|| re(r#"(/(?:home|Users)/)([^/\s"']+)"#));
// --accessToken <x>, also in the "[--accessToken, <x>, ...]" list form
static TOKEN_ARG: Lazy<Regex> = Lazy::new(|| re(r"(?i)(--(?:accessToken|xuid|clientId|session))([\s,]+)([^\s,\]]+)"));
// Legacy "Session ID is token:<token>:<uuid>"
static LEGACY_SESSION: Lazy<Regex> = Lazy::new(|| re(r"(?-u:\b)token:([^:\s]+):[0-9a-fA-F-]+"));
static TOKEN_KEY_VALUE: Lazy<Regex> = Lazy::new(|| re(
    r#"(?i)(?-u:\b)((?:access|refresh|id|session|auth|xsts|user)[_-]?token["']?\s*[:=]\s*["']?)([^\s"',;]+)"#,
));
static BEARER: Lazy<Regex> = Lazy::new(|| re(r"(?i)(?-u:\b)(Bearer\s+)(\S+)"));
static XBL: Lazy<Regex> = Lazy::new(|| re(r#"XBL3\.0 x=[^;\s]+;[^\s"',]+"#));
static JWT: Lazy<Regex> = Lazy::new(|| re(r"(?-u:\b)eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"));
// Microsoft tokens. Case-sensitive on purpose: base64 skin textures start with "ew".
static MSA_TOKEN: Lazy<Regex> = Lazy::new(|| re(r"(?-u:\b)(?:M\.[CR]\d+_[A-Za-z0-9!*$._-]{20,}|Ew[A-Za-z0-9+/]{100,}={0,2})"));
// Alphabetic TLD, so "modid@1.2.3" or "Foo@1a2b3c" are not emails
static EMAIL_RE: Lazy<Regex> = Lazy::new(|| re(r"(?i)(?-u:\b)[a-z0-9._%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}(?-u:\b)"));
static IPV4: Lazy<Regex> = Lazy::new(|| re(r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}"));
// Candidates only; each one is checked with Ipv6Addr::from_str
static IPV6: Lazy<Regex> = Lazy::new(|| re(r"[0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7}"));

/// Values that already are a marker are left alone, so redacting twice changes nothing
fn is_marker(value: &str) -> bool {
    value.starts_with('[')
}

fn replace_counted(text: &str, re: &Regex, count: &mut u32, mut f: impl FnMut(&Captures) -> Option<String>) -> String {
    re.replace_all(text, |caps: &Captures| match f(caps) {
        Some(replacement) => {
            *count += 1;
            replacement
        }
        None => caps[0].to_string(),
    })
    .into_owned()
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Words that show a line is about networking. Four-number mod versions ("lootr 1.2.3.4",
/// "Current: 1.2.3.4") look exactly like IPv4 addresses, so without one of these words
/// (or a ":port" / "/1.2.3.4" form) the number is kept: support needs mod versions.
const NETWORK_WORDS: &[&str] = &[
    "connect", "connecting", "connected", "connection", "disconnect", "disconnected", "address", "addr",
    "ip", "ipv4", "host", "hostname", "socket", "ping", "lan", "bind", "bound", "proxy", "netty",
    "remote", "peer", "dns", "resolve", "resolved", "resolving", "joined", "kicked", "login",
];

fn line_around(text: &str, start: usize, end: usize) -> &str {
    let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[end..].find('\n').map(|i| end + i).unwrap_or(text.len());
    &text[line_start..line_end]
}

fn has_network_context(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| NETWORK_WORDS.iter().any(|w| word.eq_ignore_ascii_case(w)))
}

/// IPv4 addresses, but not version numbers such as 1.20.1.2.3, forge-1.2.3.4 or "lootr 1.2.3.4"
fn redact_ipv4(text: &str, count: &mut u32) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in IPV4.find_iter(text) {
        let (start, end) = (m.start(), m.end());
        let before_ok = start == 0 || !(is_word_byte(bytes[start - 1]) || matches!(bytes[start - 1], b'.' | b'-'));
        let after_ok = match bytes.get(end) {
            None => true,
            Some(b) if is_word_byte(*b) || *b == b'-' => false,
            // "1.2.3.4." at the end of a sentence is an address, "1.2.3.4.5" is a version
            Some(b'.') => !bytes.get(end + 1).is_some_and(|n| n.is_ascii_digit()),
            Some(_) => true,
        };
        let octets_ok = m.as_str().split('.').all(|o| o.parse::<u16>().is_ok_and(|n| n <= 255));
        let local = matches!(m.as_str(), "127.0.0.1" | "0.0.0.0");
        // "/1.2.3.4" (Java socket addresses) and "1.2.3.4:25565" are always addresses
        let socket_form = (start > 0 && bytes[start - 1] == b'/')
            || (bytes.get(end) == Some(&b':') && bytes.get(end + 1).is_some_and(|b| b.is_ascii_digit()));
        let looks_like_ip = socket_form || has_network_context(line_around(text, start, end));
        if before_ok && after_ok && octets_ok && !local && looks_like_ip {
            out.push_str(&text[last..start]);
            out.push_str(IP);
            last = end;
            *count += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// IPv6 addresses. Times like 12:34:56 and code like this::add are not addresses.
fn redact_ipv6(text: &str, count: &mut u32) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in IPV6.find_iter(text) {
        let (start, end) = (m.start(), m.end());
        let candidate = m.as_str();
        let before_ok = start == 0 || !(is_word_byte(bytes[start - 1]) || bytes[start - 1] == b':');
        let after_ok = bytes.get(end).is_none_or(|b| !(is_word_byte(*b) || *b == b':'));
        let groups = candidate.split(':').filter(|g| !g.is_empty()).count();
        let is_ip = candidate
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified());
        if before_ok && after_ok && groups >= 2 && is_ip {
            out.push_str(&text[last..start]);
            out.push_str(IP);
            last = end;
            *count += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Hides secrets and personal data. `home` is the OS user folder (`dirs::home_dir()`).
/// The player's Minecraft name and UUID, server host names and mod versions are kept:
/// they are public and support needs them.
pub fn redact(text: &str, home: Option<&str>) -> (String, RedactionCounts) {
    let mut c = RedactionCounts::default();

    let (mut t, home_hits) = redact_home_counted(text, home);
    c.paths += home_hits;

    t = replace_counted(&t, &WINDOWS_USER_PATH, &mut c.paths, |caps| {
        let name = caps.get(2).or_else(|| caps.get(4))?.as_str();
        if is_marker(name) {
            return None;
        }
        let sep = caps.get(3).map(|s| s.as_str()).unwrap_or("");
        Some(format!("{}{}{}", &caps[1], USER, sep))
    });
    t = replace_counted(&t, &UNIX_USER_PATH, &mut c.paths, |caps| {
        (!is_marker(&caps[2])).then(|| format!("{}{}", &caps[1], USER))
    });

    t = replace_counted(&t, &TOKEN_ARG, &mut c.tokens, |caps| {
        (!is_marker(&caps[3])).then(|| format!("{}{}{}", &caps[1], &caps[2], TOKEN))
    });
    t = replace_counted(&t, &LEGACY_SESSION, &mut c.tokens, |caps| {
        (!is_marker(&caps[1])).then(|| format!("token:{}", TOKEN))
    });
    t = replace_counted(&t, &TOKEN_KEY_VALUE, &mut c.tokens, |caps| {
        (!is_marker(&caps[2])).then(|| format!("{}{}", &caps[1], TOKEN))
    });
    t = replace_counted(&t, &BEARER, &mut c.tokens, |caps| {
        (!is_marker(&caps[2])).then(|| format!("{}{}", &caps[1], TOKEN))
    });
    t = replace_counted(&t, &XBL, &mut c.tokens, |_| Some(format!("XBL3.0 x={}", TOKEN)));
    t = replace_counted(&t, &JWT, &mut c.tokens, |_| Some(TOKEN.to_string()));
    t = replace_counted(&t, &MSA_TOKEN, &mut c.tokens, |_| Some(TOKEN.to_string()));

    t = replace_counted(&t, &EMAIL_RE, &mut c.emails, |_| Some(EMAIL.to_string()));

    t = redact_ipv4(&t, &mut c.ips);
    t = redact_ipv6(&t, &mut c.ips);

    (t, c)
}

/// mclo.gs accepts at most 25,000 lines and 10 MiB. Big modpack logs go over that, so
/// keep the start (versions, mod list) and the end (where the crash is).
const MAX_LINES: usize = 24_000;
const HEAD_LINES: usize = 2_000;
const MAX_BYTES: usize = 9 * 1024 * 1024;

fn fit_to_limits(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let mut out = if lines.len() > MAX_LINES {
        let tail = MAX_LINES - HEAD_LINES;
        let skipped = lines.len() - HEAD_LINES - tail;
        format!(
            "{}\n[... {} lines removed by LuminaKraft Launcher to fit the upload limit ...]\n{}",
            lines[..HEAD_LINES].join("\n"),
            skipped,
            lines[lines.len() - tail..].join("\n"),
        )
    } else {
        log.to_string()
    };
    if out.len() > MAX_BYTES {
        out = keep_end(&out, MAX_BYTES);
    }
    out
}

/// The last `max_bytes` of `text`, cut on a char boundary
fn keep_end(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut start = text.len() - max_bytes;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

pub(crate) fn home_dir_string() -> Option<String> {
    dirs::home_dir().map(|p| p.to_string_lossy().into_owned())
}

/// latest.log of an instance, redacted and cut to the upload limits.
/// Returns (text, counts, truncated).
async fn load_redacted_log(modpack_id: &str) -> Result<(String, RedactionCounts, bool), String> {
    validate_modpack_id(modpack_id)?;
    let instance_dir = filesystem::get_instance_dir(modpack_id).map_err(|e| e.to_string())?;
    load_redacted_file(&instance_dir.join("logs").join("latest.log")).await
}

/// Any log file, redacted and cut to the upload limits. Missing or empty => LOG_NOT_FOUND.
/// Returns (text, counts, truncated).
async fn load_redacted_file(log_path: &Path) -> Result<(String, RedactionCounts, bool), String> {
    let bytes = tokio::fs::read(log_path).await.map_err(|_| "LOG_NOT_FOUND".to_string())?;
    // Redacting a 9 MiB log takes a moment: keep it off the async runtime threads
    tokio::task::spawn_blocking(move || {
        let raw = String::from_utf8_lossy(&bytes);
        if raw.trim().is_empty() {
            return Err("LOG_NOT_FOUND".to_string());
        }
        let (redacted, counts) = redact(&raw, home_dir_string().as_deref());
        let fitted = fit_to_limits(&redacted);
        let truncated = fitted.len() != redacted.len();
        Ok((fitted, counts, truncated))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn share_instance_log(modpack_id: String) -> Result<String, String> {
    let (content, _, _) = load_redacted_log(&modpack_id).await?;
    upload_to_mclogs(&content).await
}

/// Uploads already-redacted text to mclo.gs and returns the public link
async fn upload_to_mclogs(content: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("LuminaKraft-Launcher")
        .build()
        .map_err(|e| e.to_string())?;
    let response: MclogsResponse = client
        .post(MCLOGS_API)
        .form(&[("content", content)])
        .send()
        .await
        .map_err(|e| format!("UPLOAD_FAILED: {}", e))?
        .json()
        .await
        .map_err(|e| format!("UPLOAD_FAILED: {}", e))?;

    match (response.success, response.url) {
        (true, Some(url)) => Ok(url),
        _ => Err(format!("UPLOAD_FAILED: {}", response.error.unwrap_or_default())),
    }
}

const PREVIEW_LINES: usize = 300;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharePreview {
    counts: RedactionCounts,
    /// The last lines of what will be uploaded, already redacted
    preview_lines: Vec<String>,
    /// The log is over the upload limit: only its start and end are sent
    truncated: bool,
}

/// What "Share log" will upload, so the player can see what gets hidden first
#[tauri::command]
pub async fn preview_shared_log(modpack_id: String) -> Result<SharePreview, String> {
    let (content, counts, truncated) = load_redacted_log(&modpack_id).await?;
    Ok(make_preview(&content, counts, truncated))
}

fn make_preview(content: &str, counts: RedactionCounts, truncated: bool) -> SharePreview {
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(PREVIEW_LINES);
    SharePreview {
        counts,
        preview_lines: lines[start..].iter().map(|l| l.to_string()).collect(),
        truncated,
    }
}

/// launcher.log (this session) or launcher.old.log (the previous one). It also holds
/// every game line, so it is redacted like latest.log before it leaves the computer.
fn launcher_log_file(logs_dir: &Path, previous: bool) -> PathBuf {
    logs_dir.join(if previous { "launcher.old.log" } else { "launcher.log" })
}

fn launcher_log_path(previous: bool) -> Result<PathBuf, String> {
    let dir = crate::log_file::logs_dir().ok_or_else(|| "LOG_NOT_FOUND".to_string())?;
    Ok(launcher_log_file(&dir, previous))
}

/// What "Share launcher log" will upload (Settings → Support)
#[tauri::command]
pub async fn preview_launcher_log(previous: bool) -> Result<SharePreview, String> {
    let (content, counts, truncated) = load_redacted_file(&launcher_log_path(previous)?).await?;
    Ok(make_preview(&content, counts, truncated))
}

/// Uploads the redacted launcher log to mclo.gs and returns the link
#[tauri::command]
pub async fn share_launcher_log(previous: bool) -> Result<String, String> {
    let (content, _, _) = load_redacted_file(&launcher_log_path(previous)?).await?;
    upload_to_mclogs(&content).await
}

/// The redacted launcher log for the clipboard (its last MiB: where the error is)
#[tauri::command]
pub async fn copy_launcher_log(previous: bool) -> Result<RedactedText, String> {
    let (content, counts, _) = load_redacted_file(&launcher_log_path(previous)?).await?;
    Ok(RedactedText { text: keep_end(&content, MAX_COPY_BYTES), counts })
}

/// "Copy" sends the visible lines (at most 500); anything bigger keeps its end
const MAX_COPY_BYTES: usize = 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactedText {
    text: String,
    counts: RedactionCounts,
}

/// Redacts log lines the frontend has in memory, for the "Copy" button
#[tauri::command]
pub async fn redact_log_text(text: String) -> Result<RedactedText, String> {
    tokio::task::spawn_blocking(move || {
        // Redact first: cutting first could split a token, and its tail would no longer
        // match the patterns and be copied as is
        let (text, counts) = redact(&text, home_dir_string().as_deref());
        RedactedText { text: keep_end(&text, MAX_COPY_BYTES), counts }
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{fit_to_limits, keep_end, redact, redact_home, RedactionCounts, HEAD_LINES, MAX_BYTES, MAX_LINES};

    #[test]
    fn small_logs_are_untouched() {
        assert_eq!(fit_to_limits("a\nb"), "a\nb");
    }

    #[test]
    fn long_logs_keep_start_and_end() {
        let log: String = (0..30_000).map(|i| format!("line {}\n", i)).collect();
        let out = fit_to_limits(&log);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), MAX_LINES + 1);
        assert_eq!(lines[0], "line 0");
        assert_eq!(lines[HEAD_LINES - 1], format!("line {}", HEAD_LINES - 1));
        assert!(lines[HEAD_LINES].contains("6000 lines removed"));
        assert_eq!(*lines.last().unwrap(), "line 29999");
    }

    #[test]
    fn huge_lines_are_cut_to_the_byte_limit() {
        let log = "é".repeat(MAX_BYTES);
        let out = fit_to_limits(&log);
        assert!(out.len() <= MAX_BYTES);
        assert!(out.chars().all(|c| c == 'é'));
    }

    #[test]
    fn hides_windows_home_in_both_slash_styles() {
        let log = r"Loading C:\Users\Pepe\AppData\x.jar and C:/Users/Pepe/AppData/y.jar";
        let out = redact_home(log, Some(r"C:\Users\Pepe"));
        assert_eq!(out, r"Loading ~\AppData\x.jar and ~/AppData/y.jar");
    }

    #[test]
    fn hides_unix_home() {
        assert_eq!(redact_home("/home/pepe/.minecraft", Some("/home/pepe")), "~/.minecraft");
    }

    #[test]
    fn leaves_log_alone_without_a_usable_home() {
        assert_eq!(redact_home("C:\\x", None), "C:\\x");
        assert_eq!(redact_home("C:\\x", Some("C:\\")), "C:\\x");
    }

    // ---- redact ----

    fn r(text: &str) -> String {
        redact(text, None).0
    }

    const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJ4dWlkIjoiMjUzNTQ1NjQ1NjQ1NiJ9.c2lnbmF0dXJlX3BhcnRfaGVyZQ";

    #[test]
    fn counts_home_folder_hits() {
        let (out, c) = redact(r"C:\Users\Pepe\a C:/Users/Pepe/b", Some(r"C:\Users\Pepe"));
        assert_eq!(out, r"~\a ~/b");
        assert_eq!(c.paths, 2);
    }

    #[test]
    fn hides_other_windows_user_folders() {
        assert_eq!(r(r"at C:\Users\Pepe Garcia\mods\x.jar"), r"at C:\Users\[REDACTED_USER]\mods\x.jar");
        assert_eq!(r(r"at c:/users/Pepe%20Garcia/x"), r"at c:/users/[REDACTED_USER]/x");
        assert_eq!(r(r#"{"p":"C:\\Users\\Pepe\\x"}"#), r#"{"p":"C:\\Users\\[REDACTED_USER]\\x"}"#);
        assert_eq!(r(r"home is C:\Users\Pepe, ok"), r"home is C:\Users\[REDACTED_USER], ok");
    }

    #[test]
    fn hides_unix_and_mac_user_folders() {
        assert_eq!(r("/home/pepe/.minecraft"), "/home/[REDACTED_USER]/.minecraft");
        assert_eq!(r("/Users/pepe/Library"), "/Users/[REDACTED_USER]/Library");
    }

    #[test]
    fn hides_access_token_arguments() {
        assert_eq!(r("--username Pepe --accessToken abc123def --version 1.20.1"),
            "--username Pepe --accessToken [REDACTED_TOKEN] --version 1.20.1");
        assert_eq!(r("[--username, Pepe, --accessToken, abc123def, --xuid, 2535, --version, 1.20.1]"),
            "[--username, Pepe, --accessToken, [REDACTED_TOKEN], --xuid, [REDACTED_TOKEN], --version, 1.20.1]");
    }

    #[test]
    fn hides_legacy_session_id() {
        assert_eq!(r("Session ID is token:abc123:0f1e2d3c-1111-2222-3333-444455556666"),
            "Session ID is token:[REDACTED_TOKEN]");
    }

    #[test]
    fn hides_token_key_values() {
        assert_eq!(r(r#"{"accessToken":"abc.def","x":1}"#), r#"{"accessToken":"[REDACTED_TOKEN]","x":1}"#);
        assert_eq!(r("refresh_token=M0d3l; next"), "refresh_token=[REDACTED_TOKEN]; next");
        assert_eq!(r("ID-TOKEN: xyz"), "ID-TOKEN: [REDACTED_TOKEN]");
    }

    #[test]
    fn hides_authorization_headers() {
        assert_eq!(r("Authorization: Bearer abc.def.ghi"), "Authorization: Bearer [REDACTED_TOKEN]");
        assert_eq!(r("Authorization: XBL3.0 x=1234567;eyJabc"), "Authorization: XBL3.0 x=[REDACTED_TOKEN]");
    }

    #[test]
    fn hides_jwts_and_microsoft_tokens() {
        assert_eq!(r(&format!("token {} end", JWT)), "token [REDACTED_TOKEN] end");
        assert_eq!(r("got M.C534_BAY.0.U.-Cq7abcdefghijklmnopqrstu!"), "got [REDACTED_TOKEN]");
        let ew = format!("Ew{}", "A".repeat(120));
        assert_eq!(r(&format!("msa {} done", ew)), "msa [REDACTED_TOKEN] done");
    }

    #[test]
    fn hides_emails_but_not_mod_versions() {
        assert_eq!(r("contact pepe.garcia+mc@example.com now"), "contact [REDACTED_EMAIL] now");
        assert_eq!(r("Found modid@1.2.3 and Foo@1a2b3c"), "Found modid@1.2.3 and Foo@1a2b3c");
    }

    #[test]
    fn hides_ipv4_addresses() {
        assert_eq!(r("Connecting to 203.0.113.7, 25565"), "Connecting to [REDACTED_IP], 25565");
        assert_eq!(r("Connected to /203.0.113.7:25565"), "Connected to /[REDACTED_IP]:25565");
        assert_eq!(r("my ip is 198.51.100.23."), "my ip is [REDACTED_IP].");
        assert_eq!(r("Starting LAN game on 192.168.1.20:54321"), "Starting LAN game on [REDACTED_IP]:54321");
        assert_eq!(r("weird 10.0.0.5:25565"), "weird [REDACTED_IP]:25565");
    }

    #[test]
    fn keeps_versions_and_local_addresses() {
        for keep in [
            "Minecraft 1.20.1 with forge-47.2.0",
            "version 1.20.1.2.3",
            "forge-1.2.3.4",
            "jar v1.2.3.4",
            "bound to 127.0.0.1:25565 and 0.0.0.0",
            "999.1.1.1",
            // Real lines from a Forge log: four-number mod versions are not addresses
            "\t- lootr 1.2.3.4",
            "[ambientenvironment] Found status: BETA Current: 1.2.3.4 Target: 1.2.3.5",
        ] {
            assert_eq!(r(keep), keep);
        }
    }

    #[test]
    fn hides_ipv6_addresses() {
        assert_eq!(r("from 2001:db8::8a2e:370:7334 ok"), "from [REDACTED_IP] ok");
        assert_eq!(r("[2001:db8:0:0:0:0:2:1]:25565"), "[[REDACTED_IP]]:25565");
        assert_eq!(r("peer fe80::1"), "peer [REDACTED_IP]");
    }

    #[test]
    fn keeps_times_code_and_loopback() {
        for keep in [
            "[12:34:56] [Render thread/INFO]: Stopping!",
            "net.minecraft.Foo::add and this::add",
            "listening on ::1",
            "at 10:00:00.123",
        ] {
            assert_eq!(r(keep), keep);
        }
    }

    #[test]
    fn keeps_public_player_data() {
        let line = "[Server thread/INFO]: Pepe joined (UUID 0f1e2d3c-1111-2222-3333-444455556666) on play.servidor.com";
        assert_eq!(r(line), line);
    }

    #[test]
    fn keeps_base64_skins() {
        let skin = format!("textures: ewogICJ0aW1lc3RhbXAiIDog{}", "a".repeat(200));
        assert_eq!(r(&skin), skin);
    }

    #[test]
    fn redacting_twice_changes_nothing() {
        let log = format!(
            "--accessToken abc {} Bearer x refresh_token=y XBL3.0 x=1;z token:a:0f1e pepe@example.com connect 203.0.113.7 2001:db8::1 C:\\Users\\Pepe\\x /home/pepe/x",
            JWT
        );
        let (once, first) = redact(&log, None);
        let (twice, second) = redact(&once, None);
        assert_eq!(once, twice);
        assert_eq!(second, RedactionCounts::default());
        assert_eq!(first, RedactionCounts { tokens: 6, ips: 2, emails: 1, paths: 2 });
    }

    #[test]
    fn redacts_a_realistic_log() {
        let log = include_str!("../tests/fixtures/latest.log");
        let (out, c) = redact(log, Some(r"C:\Users\Pepe"));
        for secret in ["Pepe\\", "abc123SECRET", "eyJhbGciOi", "203.0.113.7", "2001:db8::beef", "pepe@example.com"] {
            assert!(!out.contains(secret), "{} leaked:\n{}", secret, out);
        }
        assert!(out.contains("Setting user: PepeMC"));
        assert!(out.contains("Minecraft 1.20.1"));
        assert!(c.tokens >= 2 && c.ips >= 2 && c.emails == 1 && c.paths >= 1, "{:?}", c);
    }

    #[test]
    fn copy_input_keeps_its_end() {
        assert_eq!(keep_end("abcdef", 3), "def");
        assert_eq!(keep_end("ab", 3), "ab");
    }

    #[test]
    fn launcher_log_names() {
        let dir = std::path::Path::new("logs");
        assert_eq!(super::launcher_log_file(dir, false), dir.join("launcher.log"));
        assert_eq!(super::launcher_log_file(dir, true), dir.join("launcher.old.log"));
    }

    fn temp_log_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-share-log-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn launcher_log_is_redacted_before_it_leaves() {
        let dir = temp_log_dir("redact");
        let path = super::launcher_log_file(&dir, false);
        std::fs::write(
            &path,
            "=== LuminaKraft Launcher v0.1.10 | windows x86_64 ===\n\
             [Render thread/INFO]: --accessToken eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghijklmnop\n\
             Connecting to 203.0.113.7:25565 as player@example.com\n",
        )
        .unwrap();
        let (text, counts, truncated) = super::load_redacted_file(&path).await.unwrap();
        assert!(text.starts_with("=== LuminaKraft Launcher v0.1.10"), "{text}");
        assert!(!text.contains("eyJhbGci") && !text.contains("203.0.113.7") && !text.contains("player@example.com"), "{text}");
        assert!(counts.tokens >= 1 && counts.ips == 1 && counts.emails == 1, "{counts:?}");
        assert!(!truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn missing_or_empty_launcher_log_is_log_not_found() {
        let dir = temp_log_dir("missing");
        let old = super::launcher_log_file(&dir, true);
        assert_eq!(super::load_redacted_file(&old).await.unwrap_err(), "LOG_NOT_FOUND");
        std::fs::write(&old, "  \n").unwrap();
        assert_eq!(super::load_redacted_file(&old).await.unwrap_err(), "LOG_NOT_FOUND");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Redact a real log without the UI and print only the counts:
    /// $env:LK_LOG_PATH="...\logs\latest.log"; cargo test redact_real_log -- --ignored --nocapture
    #[test]
    #[ignore]
    fn redact_real_log() {
        let path = std::env::var("LK_LOG_PATH").expect("set LK_LOG_PATH");
        let raw = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let home = dirs::home_dir().map(|p| p.to_string_lossy().into_owned());
        let (out, c) = redact(&raw, home.as_deref());
        let user = home.as_deref().and_then(|h| h.rsplit(['\\', '/']).next()).unwrap_or("");
        println!("{:?}", c);
        println!("user folder name still present: {}", !user.is_empty() && out.contains(&format!("{}\\", user)));
        println!("JWT-like still present: {}", out.contains("eyJ"));
        println!("lines changed: {}", raw.lines().zip(out.lines()).filter(|(a, b)| a != b).count());
        // Already-redacted lines with IP/token markers, to spot false positives
        for line in out.lines().filter(|l| l.contains("[REDACTED_IP]") || l.contains("[REDACTED_TOKEN]")) {
            println!("  {}", line.chars().take(170).collect::<String>());
        }
    }

    /// Speed on a big log: cargo test --release redact_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn redact_speed() {
        let line = "[12:34:56] [Render thread/INFO]: Loaded mod examplemod 1.20.1-4.2.0 from C:\\Users\\Pepe\\mods, peer 203.0.113.7\n";
        let log = line.repeat(9 * 1024 * 1024 / line.len());
        let started = std::time::Instant::now();
        let (_, c) = redact(&log, Some(r"C:\Users\Pepe"));
        println!("{} MiB in {:?}, {:?}", log.len() / (1024 * 1024), started.elapsed(), c);
    }
}
