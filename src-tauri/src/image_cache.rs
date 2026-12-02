//! Keeps modpack images on disk. Their CDN can be unreachable for hours (some
//! ISPs block its Cloudflare addresses), and the WebView's own cache expires long
//! before that. Every upload gets a new file name, so a saved copy never goes stale.

use crate::utils::downloader::{cdn_backup_of, CDN_HOST};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 200 * 1024 * 1024;

/// Only our own CDN over HTTPS: the command must not fetch whatever a page asks for
fn is_allowed_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some(CDN_HOST))
}

/// Recognised by content: the CDN's Content-Type header cannot be relied on
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn data_url(bytes: &[u8]) -> Option<String> {
    let mime = image_mime(bytes)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

fn cache_path(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{:x}", Sha256::digest(url.as_bytes())))
}

/// Deletes the oldest files until the folder fits in `max_bytes`
fn prune(dir: &Path, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| (meta.modified().ok(), meta.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

async fn download(url: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            return Err("image too large".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// From the CDN, else from its backup. The error told is the CDN's.
async fn download_with_backup(url: &str) -> Result<Vec<u8>, String> {
    match download(url).await {
        Ok(bytes) => Ok(bytes),
        Err(error) => match cdn_backup_of(url) {
            Some(backup) => download(&backup).await.map_err(|_| error),
            None => Err(error),
        },
    }
}

/// The image as a data URL: from disk when saved, else downloaded and saved
#[tauri::command]
pub(crate) async fn get_cached_image(url: String) -> Result<String, String> {
    if !is_allowed_url(&url) {
        return Err("URL not allowed".to_string());
    }
    let dir = crate::paths::launcher_root()
        .map_err(|e| e.to_string())?
        .join("meta")
        .join("images");
    let path = cache_path(&dir, &url);
    if let Some(saved) = tokio::fs::read(&path).await.ok().and_then(|b| data_url(&b)) {
        return Ok(saved);
    }

    // Saved under the CDN address, whichever server answered
    let bytes = download_with_backup(&url).await?;
    let result = data_url(&bytes).ok_or("not a supported image")?;
    // Saving is best effort: the image is shown even when the disk refuses
    if tokio::fs::create_dir_all(&dir).await.is_ok() {
        // Written aside and renamed, so a cut write is never read as a saved image
        let partial = path.with_extension("part");
        if tokio::fs::write(&partial, &bytes).await.is_ok() {
            let _ = tokio::fs::rename(&partial, &path).await;
            prune(&dir, MAX_CACHE_BYTES);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cdn_over_https_is_allowed() {
        assert!(is_allowed_url("https://cdn.luminakraft.com/modpacks/a/logo.jpg"));
        assert!(!is_allowed_url("http://cdn.luminakraft.com/logo.jpg"));
        assert!(!is_allowed_url("https://cdn.luminakraft.com.evil.test/logo.jpg"));
        assert!(!is_allowed_url("https://cdn.luminakraft.com@evil.test/logo.jpg"));
        assert!(!is_allowed_url("file:///C:/secret"));
    }

    #[test]
    fn only_images_become_data_urls() {
        assert_eq!(data_url(&[0xFF, 0xD8, 0xFF]).as_deref(), Some("data:image/jpeg;base64,/9j/"));
        assert!(data_url(b"<html>blocked</html>").is_none());
        assert!(data_url(b"").is_none());
    }

    #[test]
    fn pruning_stops_once_the_folder_fits() {
        let dir = std::env::temp_dir().join(format!("lk-image-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(dir.join(name), [0u8; 10]).unwrap();
        }
        prune(&dir, 20);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
