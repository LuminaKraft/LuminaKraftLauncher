//! "Share log": uploads an instance's latest.log to mclo.gs and returns the public link,
//! so a player can paste it in the Discord support channel.
//! mclo.gs hides IP addresses itself; here we also hide the player's OS user folder.

use std::time::Duration;

use serde::Deserialize;

use crate::{filesystem, validate_modpack_id};

const MCLOGS_API: &str = "https://api.mclo.gs/1/log";

#[derive(Deserialize)]
struct MclogsResponse {
    success: bool,
    url: Option<String>,
    error: Option<String>,
}

/// Replaces the user's home folder (it contains their OS account name) in every path.
fn redact_home(log: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| h.len() > 3) else { return log.to_string() };
    let mut out = log.replace(home, "~");
    // Java often prints Windows paths with forward slashes too
    let forward = home.replace('\\', "/");
    if forward != home {
        out = out.replace(&forward, "~");
    }
    out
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
        // Keep the end, cut on a char boundary
        let mut start = out.len() - MAX_BYTES;
        while !out.is_char_boundary(start) {
            start += 1;
        }
        out = out[start..].to_string();
    }
    out
}

#[tauri::command]
pub async fn share_instance_log(modpack_id: String) -> Result<String, String> {
    validate_modpack_id(&modpack_id)?;
    let instance_dir = filesystem::get_instance_dir(&modpack_id).map_err(|e| e.to_string())?;
    let log_path = instance_dir.join("logs").join("latest.log");
    let bytes = tokio::fs::read(&log_path).await.map_err(|_| "LOG_NOT_FOUND".to_string())?;
    let raw = String::from_utf8_lossy(&bytes);
    if raw.trim().is_empty() {
        return Err("LOG_NOT_FOUND".to_string());
    }

    let home = dirs::home_dir().map(|p| p.to_string_lossy().into_owned());
    let content = fit_to_limits(&redact_home(&raw, home.as_deref()));

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("LuminaKraft-Launcher")
        .build()
        .map_err(|e| e.to_string())?;
    let response: MclogsResponse = client
        .post(MCLOGS_API)
        .form(&[("content", content.as_str())])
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

#[cfg(test)]
mod tests {
    use super::{fit_to_limits, redact_home, HEAD_LINES, MAX_BYTES, MAX_LINES};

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
}
