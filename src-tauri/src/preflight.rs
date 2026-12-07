//! Checks before installing or updating, so the player gets a clear message with the
//! fix up front instead of a download that fails half way:
//! - free disk space,
//! - the Java runtime the launcher downloaded is still complete (antiviruses often
//!   quarantine java.exe / javaw.exe),
//! - the servers the install needs are reachable.

use serde::Serialize;
use std::path::Path;
use std::time::Duration;

#[derive(Serialize, Debug, PartialEq)]
pub struct PreflightIssue {
    /// Stable id the frontend maps to a translated explanation
    pub code: &'static str,
    pub detail: String,
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
/// Minecraft/Java downloads always come from here
const MOJANG_URLS: &[&str] = &["https://piston-meta.mojang.com/", "https://piston-data.mojang.com/"];

/// What the operation is going to install, to know whether Mojang is needed at all
#[derive(serde::Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GameTarget {
    pub minecraft_version: String,
    #[serde(default)]
    pub modloader: String,
    #[serde(default)]
    pub modloader_version: String,
}

async fn is_game_installed(target: &GameTarget) -> bool {
    let Ok(meta) = crate::meta::MetaDirectories::init().await else { return false };
    meta.is_version_installed(&target.minecraft_version).await
        && meta.is_loader_installed(&target.minecraft_version, &target.modloader, &target.modloader_version)
}

/// `scheme://host[:port]/` of a download URL
fn origin_of(url: &str) -> Option<reqwest::Url> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    reqwest::Url::parse(&parsed.origin().ascii_serialization()).ok()
}

fn classify(error: &reqwest::Error) -> &'static str {
    let chain = crate::utils::net::error_chain(error);
    if crate::utils::net::is_certificate_error_message(&chain) {
        return "network_certificate";
    }
    if error.is_timeout() {
        return "network_timeout";
    }
    if chain.contains("dns error") {
        return "network_dns";
    }
    // The system's message is translated on Windows, so look at the kind
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        if cause.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused) {
            return "network_refused";
        }
        source = cause.source();
    }
    "network_blocked"
}

/// Asks the way the downloads do (same client, proxy and certificate checks). Any HTTP answer,
/// even an error status, means the server is reachable; the download itself validates the rest.
async fn probe(client: &reqwest::Client, url: reqwest::Url, timeout: Duration) -> Option<(&'static str, String)> {
    let host = url.host_str().unwrap_or_default().to_string();
    let mut code = "network_blocked";
    for _ in 0..2 {
        match client.head(url.clone()).timeout(timeout).send().await {
            Ok(_) => return None,
            Err(error) => code = classify(&error),
        }
        if code == "network_certificate" {
            break;
        }
    }
    Some((code, host))
}

/// One issue per kind of failure, certificates first
async fn network_issues(client: &reqwest::Client, urls: &[String], timeout: Duration) -> Vec<PreflightIssue> {
    let mut origins: Vec<reqwest::Url> = urls.iter().filter_map(|u| origin_of(u)).collect();
    origins.sort();
    origins.dedup();
    let failures: Vec<(&str, String)> = futures::future::join_all(origins.into_iter().map(|url| probe(client, url, timeout)))
        .await
        .into_iter()
        .flatten()
        .collect();
    ["network_certificate", "network_dns", "network_refused", "network_timeout", "network_blocked"]
        .into_iter()
        .filter_map(|code| {
            let hosts: Vec<&str> = failures.iter().filter(|(c, _)| *c == code).map(|(_, h)| h.as_str()).collect();
            (!hosts.is_empty()).then(|| PreflightIssue { code, detail: hosts.join(", ") })
        })
        .collect()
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

pub async fn run(download_urls: Vec<String>, game: Option<GameTarget>) -> Vec<PreflightIssue> {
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

    let mut urls = download_urls;
    let installed = match &game {
        Some(target) => is_game_installed(target).await,
        None => false,
    };
    if !installed {
        urls.extend(MOJANG_URLS.iter().map(|u| u.to_string()));
    }
    // A client that cannot be built is reported by the download itself
    if let Ok(client) = crate::utils::downloader::client() {
        issues.extend(network_issues(&client, &urls, PROBE_TIMEOUT).await);
    }

    issues
}

#[tauri::command]
pub async fn preflight_check(download_urls: Vec<String>, game: Option<GameTarget>) -> Result<Vec<PreflightIssue>, String> {
    Ok(run(download_urls, game).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_the_origin_of_a_download_url() {
        let origin = |url| origin_of(url).map(String::from);
        assert_eq!(origin("https://cdn.luminakraft.com/a/b.zip?x=1").as_deref(), Some("https://cdn.luminakraft.com/"));
        assert_eq!(origin("http://user@Example.com:8443/x").as_deref(), Some("http://example.com:8443/"));
        assert_eq!(origin("C:\\local\\pack.zip"), None);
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
        ], None).await;
        println!("{:?}", issues);
        let net = issues.iter().find(|i| i.code.starts_with("network")).expect("the fake host must fail");
        assert_eq!(net.code, "network_dns");
        assert_eq!(net.detail, "does-not-exist.luminakraft.invalid");
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};

    /// Windows takes about 2 s to report a refused connection
    const QUICK: Duration = Duration::from_secs(4);

    async fn codes(client: reqwest::Client, url: &str) -> Vec<&'static str> {
        network_issues(&client, &[url.to_string()], QUICK).await.iter().map(|i| i.code).collect()
    }

    fn direct() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    fn through(proxy: &str) -> reqwest::Client {
        reqwest::Client::builder().proxy(reqwest::Proxy::all(proxy).unwrap()).build().unwrap()
    }

    /// A local port nobody listens on
    fn closed() -> String {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        format!("http://127.0.0.1:{port}")
    }

    #[tokio::test]
    async fn the_check_goes_through_the_proxy_like_the_downloads() {
        let proxy = spawn(|_| Response::Ok(Vec::new())).await;
        assert!(codes(through(&proxy.url("")), "http://pack.invalid/pack.zip").await.is_empty());
        assert_eq!(proxy.requests(), 1);
        assert_eq!(codes(through(&closed()), "http://pack.invalid/pack.zip").await, ["network_refused"]);
    }

    #[tokio::test]
    async fn failures_are_told_apart() {
        assert_eq!(codes(direct(), "http://pack.invalid/x.zip").await, ["network_dns"]);
        assert_eq!(codes(direct(), &closed()).await, ["network_refused"]);
        let silent = spawn(|_| Response::Hang).await;
        assert_eq!(codes(direct(), &silent.url("/x.zip")).await, ["network_timeout"]);
        let (untrusted, hits) = crate::utils::tls_test_server::spawn_untrusted().await;
        assert_eq!(codes(direct(), &untrusted).await, ["network_certificate"]);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn any_http_answer_means_the_server_is_reachable() {
        for code in [401, 403, 429, 503] {
            let server = spawn(move |_| Response::Status { code, retry_after: None }).await;
            assert!(codes(direct(), &server.url("/x.zip")).await.is_empty(), "{code}");
        }
    }
}
