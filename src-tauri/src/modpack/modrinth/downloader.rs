use anyhow::Result;
use std::path::{Path, PathBuf};
use std::fs;
use reqwest::Client;
use lyceris::util::hash::calculate_sha1;
use super::types::{ModrinthManifest, ModrinthFile, ModrinthVersion};

/// Download files from Modrinth modpack using direct CDN URLs
/// Unlike CurseForge, Modrinth provides direct download URLs in the manifest
pub async fn download_files_with_failed_tracking<F>(
    manifest: &ModrinthManifest, 
    instance_dir: &Path,
    emit_progress: F,
    start_percentage: f32,
    end_percentage: f32,
    override_filenames: &std::collections::HashSet<String>,
    max_concurrent_downloads: Option<usize>,
) -> Result<(Vec<serde_json::Value>, std::collections::HashSet<String>)>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    use futures::{stream, StreamExt};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::{Mutex, Semaphore};

    // Filter files that are for client (not server-only)
    let client_files: Vec<ModrinthFile> = manifest.files.iter()
        .filter(|f| {
            // Include file if:
            // 1. No env specified (default to include)
            // 2. Client is "required" or "optional"
            // 3. Client is not "unsupported"
            match &f.env {
                None => true,
                Some(env) => !matches!(env.client.as_deref(), Some("unsupported")),
            }
        })
        .cloned()
        .collect();
    
    let failed_files = Arc::new(Mutex::new(Vec::new()));
    // Files lost to the network: they get one more try at the end, and only the ones that
    // still fail are reported (looking up their project info is a request of its own)
    let pending_retry: Arc<Mutex<Vec<(ModrinthFile, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let expected_filenames = Arc::new(Mutex::new(std::collections::HashSet::new()));
    
    let total_files = client_files.len();
    let progress_range = end_percentage - start_percentage;
    let completed_count = Arc::new(AtomicUsize::new(0));
    
    // Define concurrency limit
    let max_concurrent = max_concurrent_downloads.unwrap_or(10);
    let download_semaphore = Arc::new(Semaphore::new(max_concurrent));
    
    emit_progress(
        format!("progress.downloadingModrinthFiles|{}", total_files),
        start_percentage,
        "downloading_modrinth_files".to_string()
    );
    
    println!("📥 [Modrinth] Downloading {} files in parallel (max {} concurrent)...", total_files, max_concurrent);
    
    // Prepare download tasks
    let download_tasks: Vec<_> = client_files.into_iter().map(|file| {
        let emit = emit_progress.clone();
        let instance_dir = instance_dir.to_path_buf();
        let failed_files = failed_files.clone();
        let pending_retry = pending_retry.clone();
        let expected_filenames = expected_filenames.clone();
        let override_filenames = override_filenames.clone();
        let completed_count = completed_count.clone();
        let download_semaphore = download_semaphore.clone();
        
        async move {
            // Acquire semaphore permit
            let _permit = download_semaphore.acquire().await.ok()?;
            
            // Extract filename from path
            let filename = file.path.split('/').next_back().unwrap_or(&file.path).to_string();
            
            // Add to expected filenames
            {
                let mut expected = expected_filenames.lock().await;
                expected.insert(filename.clone());
            }
            
            // Determine destination path
            let dest_path = instance_dir.join(&file.path);
            
            // Create parent directory if needed
            if let Some(parent) = dest_path.parent() {
                if !parent.exists() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            
            // Check if file already exists with correct hash
            if verify_manifest_hash_async(&dest_path, &file.hashes).await {
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_files), mod_progress, "file_already_exists".to_string());
                return Some(());
            }
            
            // Check if file is in overrides
            if override_filenames.contains(&file.path) {
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_files), mod_progress, "file_in_overrides".to_string());
                return Some(());
            }
            
            // Get download URL
            let download_url = match file.downloads.first() {
                Some(url) => url.clone(),
                None => {
                    println!("⚠️ [Modrinth] No download URL for: {}", file.path);
                    let failed_info = create_failed_file_info(&file, &filename, None).await;
                    let mut failed = failed_files.lock().await;
                    failed.push(failed_info);
                    
                    let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                    let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                    emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_files), mod_progress, "file_unavailable".to_string());
                    return Some(());
                }
            };
            
            // Download with bounded retry loop (max 5 hash mismatch retries to avoid infinite spin)
            const MAX_HASH_RETRIES: u32 = 5;
            let mut hash_retries: u32 = 0;
            // download_file already retries each mirror with growing waits; 20 more rounds on top
            // made one unreachable mod take ~11 minutes (hours for a big pack offline)
            const MAX_NETWORK_WAITS: u32 = 2;
            let mut network_waits: u32 = 0;
            // One clock for everything done for this file (retries, waits, re-downloads)
            let activity = crate::utils::downloader::Activity::new();
            loop {
                crate::utils::install_cancel::check().ok()?;
                // All the URLs the pack lists for this file, so a dead one falls back to the next
                let mut urls = file.downloads.clone();
                urls.retain(|u| !u.is_empty());
                if urls.is_empty() { urls.push(download_url.clone()); }
                match crate::utils::downloader::download_file_budgeted(&urls, &dest_path, &activity).await {
                    Ok(()) => {
                        if verify_manifest_hash_async(&dest_path, &file.hashes).await {
                            let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                            let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                            emit(
                                format!("progress.downloadingModsProgress|{}|{}", completed, total_files),
                                mod_progress,
                                "downloading_mod".to_string()
                            );
                            break;
                        } else {
                            hash_retries += 1;
                            if hash_retries >= MAX_HASH_RETRIES {
                                println!("❌ [Modrinth] Hash mismatch for {} after {} retries, marking as failed", filename, MAX_HASH_RETRIES);
                                let _ = fs::remove_file(&dest_path);
                                let failed_info = create_failed_file_info(&file, &filename, Some("SHA1 hash mismatch after retries")).await;
                                let mut failed = failed_files.lock().await;
                                failed.push(failed_info);
                                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                                let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_files), mod_progress, "file_download_error".to_string());
                                break;
                            }
                            println!("⚠️ [Modrinth] Hash mismatch for {} (attempt {}/{}), retrying...", filename, hash_retries, MAX_HASH_RETRIES);
                            let _ = fs::remove_file(&dest_path);
                            crate::utils::install_cancel::interruptible(tokio::time::sleep(crate::utils::downloader::HASH_RETRY_WAIT)).await.ok()?;
                            continue;
                        }
                    },
                    Err(e) => {
                        let error_msg = e.to_string();

                        if crate::utils::net::is_network_error_message(&error_msg) {
                            network_waits += 1;
                            if network_waits < MAX_NETWORK_WAITS {
                                println!("⚠️ [Modrinth] Network error for {} (wait {}/{}), retrying...", filename, network_waits, MAX_NETWORK_WAITS);
                                let done = completed_count.load(Ordering::Relaxed);
                                emit(
                                    "progress.waitingForNetwork".to_string(),
                                    start_percentage + (done as f32 / total_files as f32) * progress_range,
                                    "waiting_for_network".to_string(),
                                );
                                crate::utils::install_cancel::interruptible(tokio::time::sleep(crate::utils::downloader::NETWORK_WAIT)).await.ok()?;
                                continue;
                            }
                        }

                        // Fatal error
                        println!("❌ [Modrinth] Failed to download {}: {}", filename, e);
                        if crate::utils::net::is_network_error_message(&error_msg)
                            || error_msg.starts_with(crate::utils::downloader::IDLE_BUDGET_MESSAGE)
                        {
                            pending_retry.lock().await.push((file.clone(), filename.clone(), error_msg.clone()));
                        } else {
                            let failed_info = create_failed_file_info(&file, &filename, Some(&error_msg)).await;
                            let mut failed = failed_files.lock().await;
                            failed.push(failed_info);
                        }

                        let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let mod_progress = start_percentage + (completed as f32 / total_files as f32) * progress_range;
                        emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_files), mod_progress, "file_download_error".to_string());
                        break;
                    }
                }
            }
            
            Some(())
        }
    }).collect();
    
    // Execute all downloads in parallel
    let _: Vec<_> = stream::iter(download_tasks)
        .buffer_unordered(max_concurrent * 2)
        .collect()
        .await;
    
    crate::utils::install_cancel::check()?;

    // One last try for the files lost to the network: by now the connection has usually come back
    let pending = std::mem::take(&mut *pending_retry.lock().await);
    if !pending.is_empty() {
        println!("🔁 [Modrinth] Retrying {} file(s) that failed because of the network...", pending.len());
        emit_progress("progress.waitingForNetwork".to_string(), end_percentage, "waiting_for_network".to_string());
        let jobs: Vec<crate::utils::downloader::RetryJob> = pending
            .iter()
            .map(|(file, _, _)| {
                let mut urls = file.downloads.clone();
                urls.retain(|u| !u.is_empty());
                crate::utils::downloader::RetryJob { key: file.path.clone(), urls, dest: instance_dir.join(&file.path) }
            })
            .collect();
        let hashes_by_path: std::collections::HashMap<_, _> =
            pending.iter().map(|(file, _, _)| (file.path.clone(), file.hashes.clone())).collect();
        let recovered = crate::utils::downloader::retry_failed_downloads(jobs, max_concurrent, move |job| {
            hashes_by_path.get(&job.key).is_some_and(|hashes| verify_manifest_hash(&job.dest, hashes))
        })
        .await?;
        println!("✅ [Modrinth] {} file(s) recovered on the final pass", recovered.len());
        for (file, filename, error_msg) in pending {
            if !recovered.contains(&file.path) {
                let failed_info = create_failed_file_info(&file, &filename, Some(&error_msg)).await;
                failed_files.lock().await.push(failed_info);
            }
        }
        crate::utils::install_cancel::check()?;
    }

    // Extract results
    let failed_result = match Arc::try_unwrap(failed_files) {
        Ok(mutex) => mutex.into_inner(),
        Err(arc) => arc.lock().await.clone(),
    };
    
    let expected_result = match Arc::try_unwrap(expected_filenames) {
        Ok(mutex) => mutex.into_inner(),
        Err(arc) => arc.lock().await.clone(),
    };
    
    println!("✅ [Modrinth] Downloads complete! {} failed", failed_result.len());
    
    Ok((failed_result, expected_result))
}

/// Create a failed file info JSON with enriched data from Modrinth API
async fn create_failed_file_info(file: &ModrinthFile, filename: &str, error: Option<&str>) -> serde_json::Value {
    // Try to fetch project info from Modrinth using the hash
    let project_info = fetch_version_info_by_hash(&file.hashes.sha1).await;
    
    let mut info = serde_json::json!({
        "path": file.path,
        "fileName": filename,
        "sha1": file.hashes.sha1,
        "source": "modrinth"
    });
    
    // Add error if present
    if let Some(err) = error {
        info["error"] = serde_json::Value::String(err.to_string());
    }
    
    // Add download URL if available
    if let Some(url) = file.downloads.first() {
        info["url"] = serde_json::Value::String(url.clone());
    }
    
    // Add project info if we got it from API
    if let Some(version_info) = project_info {
        info["projectId"] = serde_json::Value::String(version_info.project_id);
        info["versionId"] = serde_json::Value::String(version_info.id);
        info["versionName"] = serde_json::Value::String(version_info.name);
    }
    
    info
}

/// Fetch version info from Modrinth API using file hash
async fn fetch_version_info_by_hash(sha1: &str) -> Option<ModrinthVersion> {
    #[cfg(test)]
    if !matches!(crate::test_harness::active(), Ok(None)) {
        return None;
    }
    version_info_from("https://api.modrinth.com", sha1).await
}

async fn version_info_from(api: &str, sha1: &str) -> Option<ModrinthVersion> {
    // One client for every lookup (this runs once per failed file)
    static API_CLIENT: std::sync::OnceLock<Option<Client>> = std::sync::OnceLock::new();
    let client = API_CLIENT
        .get_or_init(|| {
            Client::builder()
                .user_agent("LuminaKraftLauncher/1.0 (Modrinth API Client)")
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .ok()
        })
        .as_ref()?;
    
    let url = format!("{api}/v2/version_file/{sha1}?algorithm=sha1");
    
    // Only extra detail for the failure report: it must not delay a cancellation
    crate::utils::install_cancel::interruptible(async {
        match client.get(&url).send().await {
            Ok(response) if response.status().is_success() => {
                response.json::<ModrinthVersion>().await.ok()
            },
            _ => None
        }
    })
    .await
    .ok()
    .flatten()
}

/// AUD-036: the lookup for the failure report must not hold back a cancellation
#[cfg(test)]
#[tokio::test]
async fn cancelling_does_not_wait_for_a_silent_modrinth_lookup() {
    use crate::utils::{install_cancel::InstallCancel, test_server};
    let server = test_server::spawn(|_| test_server::Response::Hang).await;
    let api = server.url("").trim_end_matches('/').to_string();
    let cancel = InstallCancel::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        trigger.request();
    });
    let started = std::time::Instant::now();
    assert!(cancel.run(version_info_from(&api, "0000")).await.is_none());
    // The client's own timeout is 10 s: only the cancellation can end it this soon
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(server.requests(), 1);
}

async fn verify_manifest_hash_async(path: &std::path::Path, hashes: &super::types::ModrinthHashes) -> bool {
    let (path, hashes) = (path.to_path_buf(), hashes.clone());
    crate::utils::blocking(move || verify_manifest_hash(&path, &hashes)).await.unwrap_or(false)
}

fn verify_manifest_hash(path: &PathBuf, hashes: &super::types::ModrinthHashes) -> bool {
    use sha2::{Digest, Sha512};
    // Only legacy manifests with no SHA-512 may fall back to SHA-1.
    let Some(expected) = &hashes.sha512 else {
        return verify_file_hash(path, &hashes.sha1);
    };
    if expected.len() != 128 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let mut sha512 = Sha512::new();
    std::io::copy(&mut file, &mut sha512).is_ok()
        && format!("{:x}", sha512.finalize()).eq_ignore_ascii_case(expected)
}

#[cfg(test)]
#[test]
fn supplied_sha512_is_required_even_if_sha1_matches() {
    use sha2::{Digest, Sha512};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("archive.jar");
    std::fs::write(&path, b"fixture").unwrap();
    let mut hashes = super::types::ModrinthHashes {
        sha1: calculate_sha1(&path).unwrap(),
        sha512: Some(format!("{:x}", Sha512::digest(b"fixture"))),
    };
    assert!(verify_manifest_hash(&path, &hashes));
    hashes.sha512 = Some("00".repeat(64));
    assert!(!verify_manifest_hash(&path, &hashes));
    hashes.sha512 = Some(String::new());
    assert!(!verify_manifest_hash(&path, &hashes));
    hashes.sha512 = None;
    assert!(verify_manifest_hash(&path, &hashes));
}

/// `verify_file_hash` on the blocking pool, for use inside async tasks
#[cfg(test)]
pub async fn verify_file_hash_async(file_path: &std::path::Path, expected_sha1: &str) -> bool {
    let (path, sha1) = (file_path.to_path_buf(), expected_sha1.to_string());
    crate::utils::blocking(move || verify_file_hash(&path, &sha1)).await.unwrap_or(false)
}

/// Verify if a file exists and has the correct SHA1 hash
pub fn verify_file_hash(file_path: &PathBuf, expected_sha1: &str) -> bool {
    if !file_path.exists() {
        return false;
    }
    
    match calculate_sha1(file_path) {
        Ok(actual_hash) => {
            actual_hash.to_lowercase() == expected_sha1.to_lowercase()
        },
        Err(_) => false,
    }
}

#[cfg(test)]
mod final_pass_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};
    use sha1::{Digest, Sha1};

    #[tokio::test]
    async fn files_lost_to_a_network_cut_are_recovered_without_the_player_doing_anything() {
        let content = b"mrpack-mod-bytes".to_vec();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // The connection drops for the first 8 requests (both rounds of the first pass), then returns
        let server = spawn({
            let (content, hits) = (content.clone(), hits.clone());
            move |_| {
                if hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 8 {
                    Response::Cut { declared: content.len(), sent: content[..4].to_vec() }
                } else {
                    Response::Ok(content.clone())
                }
            }
        })
        .await;
        let manifest: ModrinthManifest = serde_json::from_value(serde_json::json!({
            "formatVersion": 1, "game": "minecraft", "versionId": "1.0", "name": "Test",
            "files": [{
                "path": "mods/a.jar",
                "hashes": { "sha1": format!("{:x}", Sha1::digest(&content)), "sha512": format!("{:x}", sha2::Sha512::digest(&content)) },
                "downloads": [server.url("/a.jar")],
                "fileSize": content.len()
            }],
            "dependencies": { "minecraft": "1.20.1" }
        }))
        .unwrap();
        let instance = std::env::temp_dir().join(format!("lk-mr-final-pass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&instance);

        let (failed, _) = download_files_with_failed_tracking(
            &manifest, &instance, |_, _, _| {}, 0.0, 100.0, &std::collections::HashSet::new(), Some(2),
        )
        .await
        .unwrap();

        assert!(failed.is_empty(), "the final pass should have recovered it: {:?}", failed);
        assert_eq!(std::fs::read(instance.join("mods").join("a.jar")).unwrap(), content);
        let _ = std::fs::remove_dir_all(&instance);
    }
}

#[cfg(test)]
mod blocking_tests {
    use super::*;
    use crate::utils::ticks_during;
    use sha1::{Digest, Sha1};

    #[tokio::test(flavor = "current_thread")]
    async fn hashing_a_big_file_does_not_freeze_the_runtime() {
        let dir = std::env::temp_dir().join(format!("lk_blocking_mr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.jar");
        let bytes = vec![7u8; 64 * 1024 * 1024];
        std::fs::write(&path, &bytes).unwrap();
        let sha1 = format!("{:x}", Sha1::digest(&bytes));

        let (ok, ticks) = ticks_during(verify_file_hash_async(&path, &sha1)).await;
        assert!(ok, "the hash should still match");
        assert!(ticks >= 3, "the runtime was blocked while hashing (only {} ticks)", ticks);
        assert!(!verify_file_hash_async(&path, &"00".repeat(20)).await);
        assert!(!verify_file_hash_async(&dir.join("missing.jar"), &sha1).await);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod waiting_message_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};
    use sha1::{Digest, Sha1};
    use std::sync::{Arc, Mutex as StdMutex};

    #[tokio::test]
    async fn the_player_sees_waiting_for_network_while_files_download() {
        let content = b"mrpack-mod-bytes".to_vec();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // The first round of 4 attempts is cut; the connection is back for the second round
        let server = spawn({
            let (content, hits) = (content.clone(), hits.clone());
            move |_| {
                if hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 4 {
                    Response::Cut { declared: content.len(), sent: content[..4].to_vec() }
                } else {
                    Response::Ok(content.clone())
                }
            }
        })
        .await;
        let manifest: ModrinthManifest = serde_json::from_value(serde_json::json!({
            "formatVersion": 1, "game": "minecraft", "versionId": "1.0", "name": "Test",
            "files": [{
                "path": "mods/a.jar",
                "hashes": { "sha1": format!("{:x}", Sha1::digest(&content)), "sha512": format!("{:x}", sha2::Sha512::digest(&content)) },
                "downloads": [server.url("/a.jar")],
                "fileSize": content.len()
            }],
            "dependencies": { "minecraft": "1.20.1" }
        }))
        .unwrap();
        let instance = std::env::temp_dir().join(format!("lk-mr-waiting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&instance);
        let events: Arc<StdMutex<Vec<(String, f32, String)>>> = Arc::default();
        let sink = events.clone();

        let (failed, _) = download_files_with_failed_tracking(
            &manifest, &instance, move |m, p, s| sink.lock().unwrap().push((m, p, s)), 10.0, 90.0,
            &std::collections::HashSet::new(), Some(2),
        )
        .await
        .unwrap();

        assert!(failed.is_empty(), "{:?}", failed);
        let events = events.lock().unwrap();
        // The file recovered by itself, so the end-of-install pass (which reports at 90 %) never ran
        let waiting: Vec<_> = events.iter().filter(|(m, _, _)| m == "progress.waitingForNetwork").collect();
        assert!(!waiting.is_empty(), "no waiting-for-network message during the file download");
        assert!(waiting.iter().all(|(_, p, s)| *p < 90.0 && s == "waiting_for_network"), "{:?}", waiting);
        let _ = std::fs::remove_dir_all(&instance);
    }
}
