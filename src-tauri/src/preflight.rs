//! Checks before installing or updating, so the player gets a clear message with the
//! fix up front instead of a download that fails half way:
//! - free disk space,
//! - the Java runtime the launcher downloaded is still complete (antiviruses often
//!   quarantine java.exe / javaw.exe),
//! - the servers the install needs are reachable.

use crate::utils::downloader::{CDN_BACKUP_HOST, CDN_HOST};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

#[derive(Serialize, Debug, PartialEq)]
pub struct PreflightIssue {
    /// Stable id the frontend maps to a translated explanation
    pub code: &'static str,
    pub detail: String,
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Minecraft/Java downloads always come from here
const MOJANG_HOSTS: &[&str] = &["piston-meta.mojang.com", "piston-data.mojang.com"];

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
    let host = host.split(':').next()?;
    (!host.is_empty()).then(|| host.to_lowercase())
}

async fn reachable(host: &str) -> bool {
    matches!(
        tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::TcpStream::connect((host, 443))).await,
        Ok(Ok(_))
    )
}

/// Our CDN counts as reachable when its backup is: downloads fall back to it
async fn served(host: &str) -> bool {
    reachable(host).await || (host == CDN_HOST && reachable(CDN_BACKUP_HOST).await)
}

/// Java runtimes (meta/java_versions/<runtime>) whose bin folder lost the java executable
fn damaged_java_runtimes(java_dir: &Path) -> Vec<String> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let Ok(entries) = std::fs::read_dir(java_dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|runtime| {
            // Mojang runtimes keep bin/ at the root, or under jre.bundle/Contents/Home on macOS
            let candidates = [
                runtime.path().join("bin"),
                runtime.path().join("jre.bundle").join("Contents").join("Home").join("bin"),
            ];
            let bin = candidates.iter().find(|b| b.is_dir())?;
            (!bin.join(exe).exists()).then(|| runtime.file_name().to_string_lossy().into_owned())
        })
        .collect()
}

pub async fn run(download_urls: Vec<String>) -> Vec<PreflightIssue> {
    let mut issues = Vec::new();
    let root = match crate::paths::launcher_root() {
        Ok(root) => root,
        Err(_) => return issues,
    };

    if let Some(free) = crate::launcher::free_disk_bytes(&root) {
        if free < crate::launcher::MIN_FREE_DISK_BYTES {
            issues.push(PreflightIssue {
                code: "disk_space",
                detail: format!("{} MB free, {} MB needed", free / (1024 * 1024), crate::launcher::MIN_FREE_DISK_BYTES / (1024 * 1024)),
            });
        }
    }

    let damaged = damaged_java_runtimes(&root.join(crate::meta::META_FOLDER_NAME).join(crate::meta::JAVA_FOLDER_NAME));
    if !damaged.is_empty() {
        issues.push(PreflightIssue { code: "java_damaged", detail: damaged.join(", ") });
    }

    let mut hosts: Vec<String> = download_urls.iter().filter_map(|u| host_of(u)).collect();
    hosts.extend(MOJANG_HOSTS.iter().map(|h| h.to_string()));
    hosts.sort();
    hosts.dedup();
    let checks = futures::future::join_all(hosts.iter().map(|h| served(h))).await;
    let unreachable: Vec<String> = hosts.iter().zip(checks).filter(|(_, ok)| !ok).map(|(h, _)| h.clone()).collect();
    if !unreachable.is_empty() {
        let code = if unreachable.len() == hosts.len() { "network_offline" } else { "network_blocked" };
        issues.push(PreflightIssue { code, detail: unreachable.join(", ") });
    }

    issues
}

#[tauri::command]
pub async fn preflight_check(download_urls: Vec<String>) -> Result<Vec<PreflightIssue>, String> {
    Ok(run(download_urls).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_hosts_from_urls() {
        assert_eq!(host_of("https://cdn.luminakraft.com/a/b.zip?x=1").as_deref(), Some("cdn.luminakraft.com"));
        assert_eq!(host_of("https://user@Example.com:8443/x").as_deref(), Some("example.com"));
        assert_eq!(host_of("C:\\local\\pack.zip"), None);
    }

    #[test]
    fn finds_java_runtimes_missing_their_executable() {
        let dir = std::env::temp_dir().join(format!("lk-java-{}", std::process::id()));
        let exe = if cfg!(windows) { "java.exe" } else { "java" };
        std::fs::create_dir_all(dir.join("ok/bin")).unwrap();
        std::fs::write(dir.join("ok/bin").join(exe), b"").unwrap();
        std::fs::create_dir_all(dir.join("quarantined/bin")).unwrap();
        std::fs::create_dir_all(dir.join("not-a-runtime")).unwrap();
        assert_eq!(damaged_java_runtimes(&dir), vec!["quarantined".to_string()]);
        assert!(damaged_java_runtimes(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Real network check against the internet: cargo test preflight_real -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn preflight_real() {
        let issues = run(vec![
            "https://cdn.modrinth.com/data/x.mrpack".to_string(),
            "https://does-not-exist.luminakraft.invalid/x.zip".to_string(),
        ]).await;
        println!("{:?}", issues);
        let net = issues.iter().find(|i| i.code.starts_with("network")).expect("the fake host must fail");
        assert_eq!(net.code, "network_blocked");
        assert_eq!(net.detail, "does-not-exist.luminakraft.invalid");
    }
}
