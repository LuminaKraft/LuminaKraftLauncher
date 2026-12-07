use anyhow::Result;
use std::path::{Path, PathBuf};
use std::fs;
use std::sync::RwLock;
use reqwest::Client;
use std::time::Duration;
use crate::utils::install_cancel::{interruptible, Cancelled};
use crate::utils::net::is_network_error_message;
use crate::utils::downloader::{idle_budget, retry_after};
use lyceris::util::hash::calculate_sha1;
use crate::utils::downloader::{download_file_budgeted, mirrors_for, retry_failed_downloads, Activity, CdnUnauthorized, RetryJob, HASH_RETRY_WAIT, NETWORK_WAIT, IDLE_BUDGET_MESSAGE};
use super::types::{CurseForgeManifest, ModFileInfo, ApiResponse, GetModFilesRequest, EdgeFunctionRequest, FileHash};
use crate::modpack::is_plain_file_name;



/// Production Supabase project: used whenever the app is not told to use another one.
const DEFAULT_SUPABASE_URL: &str = "https://iytnvsdsqvbdoqesyweo.supabase.co";

static SUPABASE_URL_OVERRIDE: RwLock<Option<String>> = RwLock::new(None);

/// Point the CurseForge proxy at another Supabase project (e.g. the local stack, `http://127.0.0.1:54321`).
/// `None` or an empty value restores the production URL.
pub fn set_proxy_base_url(supabase_url: Option<&str>) {
    let value = supabase_url.map(|u| u.trim().trim_matches('"').trim_end_matches('/').to_string()).filter(|u| !u.is_empty());
    if let Ok(mut guard) = SUPABASE_URL_OVERRIDE.write() {
        *guard = value;
    }
}

fn build_proxy_url(supabase_url: Option<&str>) -> String {
    format!("{}/functions/v1/curseforge-proxy", supabase_url.unwrap_or(DEFAULT_SUPABASE_URL))
}

fn proxy_base_url() -> String {
    let guard = SUPABASE_URL_OVERRIDE.read().ok();
    build_proxy_url(guard.as_ref().and_then(|g| g.as_deref()))
}

#[cfg(test)]
mod proxy_url_tests {
    use super::*;

    #[test]
    fn defaults_to_production() {
        assert_eq!(build_proxy_url(None), "https://iytnvsdsqvbdoqesyweo.supabase.co/functions/v1/curseforge-proxy");
    }

    #[test]
    fn builds_url_for_local_stack() {
        assert_eq!(build_proxy_url(Some("http://127.0.0.1:54321")), "http://127.0.0.1:54321/functions/v1/curseforge-proxy");
    }

    #[test]
    fn override_is_normalised_and_resettable() {
        set_proxy_base_url(Some(" \"http://127.0.0.1:54321/\" "));
        assert_eq!(proxy_base_url(), "http://127.0.0.1:54321/functions/v1/curseforge-proxy");
        set_proxy_base_url(None);
        assert_eq!(proxy_base_url(), build_proxy_url(None));
        set_proxy_base_url(Some(""));
        assert_eq!(proxy_base_url(), build_proxy_url(None));
    }
}

/// Mod info already received, by batch number. Kept across calls so that retrying after a
/// network failure only asks for the batches that are still missing.
pub type BatchCache = std::collections::BTreeMap<usize, Vec<ModFileInfo>>;

/// Fetch mod file information in batches from CurseForge API
pub async fn fetch_mod_files_batch<P>(file_ids: &[i64], auth_token: Option<&str>, anon_key: &str, on_progress: P) -> Result<Vec<ModFileInfo>> 
where P: Fn(usize, usize) + Send + Sync
{
    fetch_mod_files_within_budget(&proxy_base_url(), file_ids, auth_token, anon_key, idle_budget(), on_progress, || {}).await
}

/// All the mod info, waiting out network failures. One budget without progress (no new batch)
/// covers requests, retries, `Retry-After` and waits, and cancelling is seen during all of them.
async fn fetch_mod_files_within_budget<P, W>(
    proxy_url: &str,
    file_ids: &[i64],
    auth_token: Option<&str>,
    anon_key: &str,
    budget: Duration,
    on_progress: P,
    on_wait: W,
) -> Result<Vec<ModFileInfo>>
where P: Fn(usize, usize) + Send + Sync, W: Fn() + Send + Sync
{
    let activity = Activity::new();
    let last_error = std::sync::Mutex::new(String::from("no answer"));
    let work = async {
        let mut cache = BatchCache::new();
        let mut auth = auth_token.map(str::to_string);
        loop {
            match fetch_mod_files_batch_cached(proxy_url, file_ids, &mut auth, anon_key, &mut cache, &activity, budget, &on_progress).await {
                Err(e) if is_network_error_message(&e.to_string()) => {
                    *crate::utils::lock_or_recover(&last_error) = e.to_string();
                    on_wait();
                    println!("⚠️ Network error fetching mod info, waiting for connection...");
                    tokio::time::sleep(NETWORK_WAIT).await;
                }
                result => break result,
            }
        }
    };
    let watchdog = async {
        while activity.idle() < budget {
            tokio::time::sleep(budget.saturating_sub(activity.idle()).min(Duration::from_secs(1))).await;
        }
    };
    // Nothing here writes to disk, so the whole fetch can be dropped at any point
    interruptible(async {
        tokio::select! {
            result = work => result,
            _ = watchdog => Err(anyhow::anyhow!(
                "Network error reaching CurseForge API, no progress for {}s: {}",
                budget.as_secs(), crate::utils::lock_or_recover(&last_error)
            )),
        }
    }).await?
}

/// Same as `fetch_mod_files_batch`, but batches already in `cache` are not requested again and
/// every batch that succeeds is stored there, even if a later one fails. Without this, each
/// "waiting for the network" round started over from batch 1.
#[allow(clippy::too_many_arguments)]
async fn fetch_mod_files_batch_cached<P>(
    proxy_url: &str,
    file_ids: &[i64],
    auth: &mut Option<String>,
    anon_key: &str,
    cache: &mut BatchCache,
    activity: &Activity,
    budget: Duration,
    on_progress: P,
) -> Result<Vec<ModFileInfo>>
where P: Fn(usize, usize) + Send + Sync
{
    if file_ids.is_empty() {
        return Ok(Vec::new());
    }
    #[cfg(test)]
    let fixture_proxy = crate::test_harness::active()?
        .map(|fixture| fixture.url("/curseforge")).transpose()?;
    #[cfg(test)]
    let proxy_url = fixture_proxy.as_deref().unwrap_or(proxy_url);
    let build_client = || Client::builder()
        .user_agent("LKLauncher/1.0 (CurseForge API Client)")
        .timeout(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(10))
        .pool_idle_timeout(std::time::Duration::from_secs(30))
        .pool_idle_timeout(std::time::Duration::from_secs(30))
        .pool_max_idle_per_host(10)
        .build();
    #[cfg(test)]
    let client = if let Some(fixture) = crate::test_harness::active()? {
        fixture.client(proxy_url)?
    } else {
        build_client()?
    };
    #[cfg(not(test))]
    let client = build_client()?;
    
    // Use Supabase Edge Function for CurseForge proxy
    let proxy_base_url = proxy_url;
    const BATCH_SIZE: usize = 50;
    let mut last_error = None;
    
    let total_batches = file_ids.len().div_ceil(BATCH_SIZE);
    
    for (batch_idx, chunk) in file_ids.chunks(BATCH_SIZE).enumerate() {
        let current_batch = batch_idx + 1;

        // Received on an earlier round
        if cache.contains_key(&batch_idx) {
            on_progress(current_batch, total_batches);
            continue;
        }
        
        // Wrap request in Edge Function format
        let edge_request = EdgeFunctionRequest {
            endpoint: "/mods/files".to_string(),
            method: "POST".to_string(),
            body: GetModFilesRequest {
                file_ids: chunk.to_vec(),
            },
        };

        let max_retries = 5;
        let mut response = None;
        let mut batch_error = None;

        // Report progress
        on_progress(current_batch, total_batches);

        let mut attempt = 0;
        while attempt < max_retries {
            attempt += 1;
            if attempt == 1 {
                println!("🌐 Fetching mod info batch {}/{} (size: {})", current_batch, total_batches, chunk.len());
            } else {
                 println!("🌐 Retrying mod info batch {}/{} (attempt {}/{})", current_batch, total_batches, attempt, max_retries);
            }

            // Build the request with optional auth
            let mut request = client
                .post(proxy_base_url)
                .header("Content-Type", "application/json")
                .header("apikey", anon_key);
            
            if let Some(token) = auth.as_deref() {
                request = request.header("Authorization", token);
            }

            request = request.json(&edge_request);
            
            match request.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    
                    if status.is_success() {
                        response = Some(resp);
                        batch_error = None;
                        break;
                    } else if status == 404 {
                        // 404 is acceptable - some files might not exist
                        response = Some(resp);
                        batch_error = None;
                        break;
                    } else if status == 401 {
                        // An expired session must not stop a download that anyone may make:
                        // try once as anonymous (this endpoint accepts it, with lower limits)
                        let anonymous = format!("Bearer {}", anon_key);
                        if !anon_key.is_empty() && auth.as_deref().is_some_and(|token| token != anonymous) {
                            println!("⚠️ CurseForge proxy rejected the session (401), continuing without it");
                            *auth = Some(anonymous);
                            attempt -= 1;
                            continue;
                        }
                        let error_text = resp.text().await.unwrap_or_default();
                        println!("❌ CurseForge API authentication failed (401)");
                        batch_error = Some(anyhow::anyhow!("CurseForge API authentication failed (401). Response: {}", error_text));
                        break;
                    } else if status == 403 {
                        // 403 Forbidden - critical error, don't retry
                        println!("❌ CurseForge API access forbidden (403) - Permission denied");
                        batch_error = Some(anyhow::anyhow!("CurseForge API access forbidden (403). The launcher does not have permission to access this content."));
                        break;
                    } else if status == 429 {
                        let wait = retry_after(&resp).unwrap_or_else(|| Duration::from_secs(2u64.pow(attempt as u32)));
                        // Not worth starting a wait the budget cannot cover
                        if attempt < max_retries && wait < budget.saturating_sub(activity.idle()) {
                            println!("⚠️ CurseForge API rate limited (429), retrying in {:?}...", wait);
                            tokio::time::sleep(wait).await;
                            continue;
                        }
                        let anonymous = auth.as_deref().is_none_or(|token| token == format!("Bearer {}", anon_key));
                        let advice = if anonymous {
                            "Create a LuminaKraft account to increase your download limits."
                        } else {
                            "Wait a few minutes and try again."
                        };
                        println!("❌ CurseForge API rate limit exceeded");
                        batch_error = Some(anyhow::anyhow!("Rate limit exceeded (429). {}", advice));
                        break;
                    } else if status.is_server_error() && attempt < max_retries {
                        // Server error - retry
                        println!("⚠️ CurseForge API server error ({}), retrying...", status);
                        let delay_ms = 1000 * attempt;
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                        continue;
                    } else {
                        // Other HTTP errors
                        batch_error = Some(anyhow::anyhow!("CurseForge API error: HTTP {} - {}", status.as_u16(), status.canonical_reason().unwrap_or("Unknown error")));
                        break;
                    }
                },
                Err(e) => {
                    let chain = crate::utils::net::error_chain(&e);
                    if crate::utils::net::is_certificate_error_message(&chain) {
                        batch_error = Some(anyhow::anyhow!("{}: {}", crate::utils::net::CERTIFICATE_ERROR, chain));
                        break;
                    }
                    if attempt < max_retries {
                        println!("⚠️ CurseForge API connection error, retrying... ({})", e);
                        let delay_ms = 200 * attempt;
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                        continue;
                    } else {
                        batch_error = Some(anyhow::anyhow!("Failed to connect to CurseForge API after {} attempts: {}", max_retries, e));
                        break;
                    }
                }
            }
        }
        
        // Handle the response or error for this batch
        if let Some(error) = batch_error {
            last_error = Some(error);
            println!("❌ CurseForge API batch failed: {}", last_error.as_ref().unwrap());
            // Continue to next batch - we'll decide later if this is fatal
        } else if let Some(response) = response {
            match response.text().await {
                Ok(response_text) => {
                    match serde_json::from_str::<ApiResponse<Vec<ModFileInfo>>>(&response_text) {
                        Ok(api_response) => {
                            cache.insert(batch_idx, api_response.data);
                            activity.touch();
                        },
                        Err(e) => {
                            last_error = Some(anyhow::anyhow!("Failed to parse CurseForge API response: {}", e));
                            println!("❌ Failed to parse CurseForge response: {}", e);
                        }
                    }
                },
                Err(e) => {
                    last_error = Some(anyhow::anyhow!("Failed to read CurseForge API response: {}", e));
                    println!("❌ Failed to read CurseForge response: {}", e);
                }
            }
        }
        
        // Delay between batches
        if chunk != file_ids.chunks(BATCH_SIZE).last().unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
    
    let all_file_infos: Vec<ModFileInfo> = cache.values().flatten().cloned().collect();

    // Check if we got any successful responses
    if all_file_infos.is_empty() && !file_ids.is_empty() {
        // No file info retrieved and we expected some - this is an error
        if let Some(error) = last_error {
            return Err(error);
        } else {
            return Err(anyhow::anyhow!("Failed to retrieve any mod file information from CurseForge API. All requests failed."));
        }
    }
    
    // A failed batch means up to BATCH_SIZE mods are missing from the list. Continuing would
    // install an incomplete modpack silently, and the cleanup step would treat the missing
    // mods as obsolete and delete them from an existing install. Fail the whole fetch instead
    // so the caller can retry or show the error.
    if let Some(error) = last_error {
        println!("❌ Some CurseForge API requests failed, aborting to avoid an incomplete install: {}", error);
        return Err(error);
    }

    Ok(all_file_infos)
}

/// True when a .zip is a shader pack (has a top-level `shaders/` folder)
pub fn is_shader_pack(path: &std::path::Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else { return false };
    let Ok(archive) = zip::ZipArchive::new(file) else { return false };
    let is_shader = archive.file_names().filter_map(|name| name.ok()).any(|n| n.replace('\\', "/").starts_with("shaders/"));
    is_shader
}

fn move_to_shaderpacks(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)?;
    }
    Ok(())
}

/// Verify if a file exists and has the correct hash
pub fn verify_file_hash(file_path: &PathBuf, expected_hashes: &[FileHash]) -> bool {
    if !file_path.exists() || expected_hashes.is_empty() {
        return false;
    }

    for hash in expected_hashes.iter() {
        let calculated_hash = match hash.algo {
            1 => { // SHA1
                match calculate_sha1(file_path) {
                    Ok(h) => h,
                    Err(_) => continue,
                }
            },
            _ => continue,
        };
        
        if let Some(expected_value) = &hash.value {
            if calculated_hash.to_lowercase() == expected_value.to_lowercase() {
                return true;
            }
        }
    }

    false
}

/// `verify_file_hash` on the blocking pool, for use inside async tasks
pub async fn verify_file_hash_async(file_path: &Path, expected_hashes: &[FileHash]) -> bool {
    let (path, hashes) = (file_path.to_path_buf(), expected_hashes.to_vec());
    crate::utils::blocking(move || verify_file_hash(&path, &hashes)).await.unwrap_or(false)
}

/// `is_shader_pack` on the blocking pool (it opens the zip and reads its directory)
async fn is_shader_pack_async(path: &Path) -> bool {
    let path = path.to_path_buf();
    crate::utils::blocking(move || is_shader_pack(&path)).await.unwrap_or(false)
}

/// `move_to_shaderpacks` on the blocking pool (it may fall back to copying the file)
async fn move_to_shaderpacks_async(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    crate::utils::blocking(move || move_to_shaderpacks(&from, &to))
        .await
        .unwrap_or_else(|| Err(std::io::Error::other("shader pack move task panicked")))
}

/// A mod to try again at the end of the install
struct RetryCandidate {
    file_id: i64,
    job: RetryJob,
    hashes: Vec<FileHash>,
    is_resourcepack: bool,
    shader_path: PathBuf,
}

/// Download mods with progress tracking and failed mod detection
/// Progress ranges from start_percentage to end_percentage proportionally
/// override_filenames: Set of filenames present in the modpack's overrides folder
///                     These files will NOT be marked as failed even if they have no download URL
#[allow(clippy::too_many_arguments)]
pub async fn download_mods_with_failed_tracking<F>(
    manifest: &CurseForgeManifest, 
    instance_dir: &Path,
    emit_progress: F,
    start_percentage: f32,
    end_percentage: f32,
    auth_token: Option<&str>,
    anon_key: &str,
    override_filenames: &std::collections::HashSet<String>,
    pre_fetched_infos: Option<Vec<ModFileInfo>>,
    reused: &std::collections::BTreeMap<i64, PathBuf>,
    max_concurrent_downloads: Option<usize>,
) -> Result<Vec<serde_json::Value>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    use futures::{stream, StreamExt};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::{Mutex, Semaphore};

    let mods_dir = instance_dir.join("mods");
    if !mods_dir.exists() {
        fs::create_dir_all(&mods_dir)?;
    }

    let file_ids: Vec<i64> = manifest.files.iter().map(|f| f.file_id).collect();
    
    emit_progress(
        "progress.fetchingModInfo".to_string(),
        start_percentage + 5.0,
        "fetching_mod_info".to_string()
    );
    
    let all_file_infos = if let Some(infos) = pre_fetched_infos {
        infos
    } else {
        let waiting = emit_progress.clone();
        let fetched = fetch_mod_files_within_budget(&proxy_base_url(), &file_ids, auth_token, anon_key, idle_budget(), |current, total| {
            let percent = start_percentage + (current as f32 / total as f32) * 5.0;
            emit_progress(
                format!("progress.fetchingModInfoBatch|{}|{}", current, total),
                percent,
                "fetching_mod_info".to_string()
            );
        }, move || waiting("progress.waitingForNetwork".to_string(), start_percentage, "waiting_for_network".to_string())).await;
        match fetched {
            Ok(infos) => infos,
            Err(e) => {
                if !is_network_error_message(&e.to_string()) && !e.is::<Cancelled>() {
                    emit_progress(
                        format!("progress.curseforgeApiError|{}", e),
                        start_percentage,
                        "curseforge_api_error".to_string()
                    );
                }
                return Err(e);
            }
        }
    };
    
    let failed_mods = Arc::new(Mutex::new(Vec::new()));
    // Mods that failed for network reasons: they get one more try at the end
    let retry_candidates: Arc<Mutex<Vec<RetryCandidate>>> = Arc::new(Mutex::new(Vec::new()));
    let mut file_id_to_project: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    
    for manifest_file in &manifest.files {
        file_id_to_project.insert(manifest_file.file_id, manifest_file.project_id);
    }
    
    let total_mods = all_file_infos.len();
    let progress_range = end_percentage - start_percentage;
    let completed_count = Arc::new(AtomicUsize::new(0));
    
    // Define concurrency limit for parallel downloads
    let max_concurrent = max_concurrent_downloads.unwrap_or(10);
    let download_semaphore = Arc::new(Semaphore::new(max_concurrent));
    
    println!("📥 Downloading {} mods in parallel (max {} concurrent)...", total_mods, max_concurrent);
    
    // Drain in-flight writers after the first denial without starting more downloads.
    let cdn_denied = std::sync::atomic::AtomicBool::new(false);
    // Prepare download tasks
    let download_tasks: Vec<_> = all_file_infos.iter().map(|file_info| {
        let emit = emit_progress.clone();
        let mods_dir = mods_dir.clone();
        let instance_dir = instance_dir.to_path_buf();
        let failed_mods = failed_mods.clone();
        let retry_candidates = retry_candidates.clone();
        let completed_count = completed_count.clone();
        let override_filenames = override_filenames.clone();
        let file_id_to_project = file_id_to_project.clone();
        let download_semaphore = download_semaphore.clone();
        let file_info = file_info.clone();
        let cdn_denied = &cdn_denied;
        
        async move {
            // Acquire semaphore permit
            let _permit = download_semaphore.acquire().await.ok()?;
            if cdn_denied.load(Ordering::Acquire) {
                return None;
            }
            
            let file_name = file_info.file_name.as_deref().unwrap_or("unknown_file");
            // The name comes from the proxy and is joined onto the instance folders below
            if !file_info.file_name.as_deref().is_some_and(is_plain_file_name) {
                println!("❌ Refusing unsafe file name from CurseForge: {:?}", file_info.file_name);
                let project_id = file_id_to_project.get(&file_info.id).copied().unwrap_or(file_info.mod_id.unwrap_or(-1));
                failed_mods.lock().await.push(serde_json::json!({
                    "projectId": project_id,
                    "fileId": file_info.id,
                    "fileName": file_name,
                    "error": "UNSAFE_FILE_NAME"
                }));
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_download_error".to_string());
                return Some(());
            }
            if reused.contains_key(&file_info.id) {
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), progress, "mod_already_exists".to_string());
                return Some(());
            }
            let is_resourcepack = file_name.to_lowercase().ends_with(".zip");
            let target_dir = if is_resourcepack {
                let rp_dir = instance_dir.join("resourcepacks");
                if !rp_dir.exists() {
                    let _ = fs::create_dir_all(&rp_dir);
                }
                rp_dir
            } else {
                mods_dir.clone()
            };
            let mod_path = target_dir.join(file_name);
            // Shader packs are .zip too but belong in shaderpacks/ (Iris/Oculus only look there)
            let shader_path = instance_dir.join("shaderpacks").join(file_name);
            if is_resourcepack && verify_file_hash_async(&shader_path, &file_info.hashes).await {
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_already_exists".to_string());
                return Some(());
            }
            
            // Handle files without download URL
            let download_url = match &file_info.download_url {
                Some(url) if !url.is_empty() => url.clone(),
                _ => {
                    // Check if file exists in mods/ folder
                    if verify_file_hash_async(&mod_path, &file_info.hashes).await {
                        let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                        emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_already_exists".to_string());
                        return Some(());
                    }

                    // Check resourcepacks folder
                    let resourcepack_path = instance_dir.join("resourcepacks").join(file_name);
                    if verify_file_hash_async(&resourcepack_path, &file_info.hashes).await {
                        let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                        emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_already_exists".to_string());
                        return Some(());
                    }

                    // Check if file is in overrides (override_filenames contains paths like "mods/file.jar")
                    let mods_path = format!("mods/{}", file_name);
                    let resourcepacks_path = format!("resourcepacks/{}", file_name);
                    if override_filenames.contains(&mods_path) || override_filenames.contains(&resourcepacks_path) || override_filenames.contains(file_name) {
                        let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                        emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_in_overrides".to_string());
                        println!("✓ File {} will be extracted from overrides", file_name);
                        return Some(());
                    }

                    // Mark as failed
                    let project_id = file_id_to_project.get(&file_info.id).copied().unwrap_or(file_info.mod_id.unwrap_or(-1));
                    let mut failed = failed_mods.lock().await;
                    failed.push(serde_json::json!({
                        "projectId": project_id,
                        "fileId": file_info.id,
                        "fileName": file_name
                    }));
                    
                    let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                    let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                    emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_unavailable".to_string());
                    return Some(());
                }
            };
            
            // Check if file already exists with correct hash
            if verify_file_hash_async(&mod_path, &file_info.hashes).await {
                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_already_exists".to_string());
                return Some(());
            }
            
            // Download with bounded retry loop so a bad mirror or dead network can't hang the install
            const MAX_HASH_RETRIES: u32 = 5;
            // download_file already retries each mirror with growing waits; 20 more rounds on top
            // made one unreachable mod take ~11 minutes (hours for a big pack offline)
            const MAX_NETWORK_WAITS: u32 = 2;
            let mut hash_retries: u32 = 0;
            let mut network_waits: u32 = 0;
            // One clock for everything done for this mod (retries, waits, re-downloads): a mod
            // that receives nothing for IDLE_BUDGET is failed instead of stalling the install
            let activity = Activity::new();
            loop {
                if cdn_denied.load(Ordering::Acquire) || crate::utils::install_cancel::check().is_err() {
                    return None;
                }
                match download_file_budgeted(&mirrors_for(&download_url), &mod_path, &activity).await {
                    Ok(()) => {
                        if verify_file_hash_async(&mod_path, &file_info.hashes).await {
                            if is_resourcepack && is_shader_pack_async(&mod_path).await {
                                if let Err(e) = move_to_shaderpacks_async(&mod_path, &shader_path).await {
                                    println!("⚠️ Could not move shader pack {}: {}", file_name, e);
                                }
                            }
                            let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                            let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                            emit(
                                format!("progress.downloadingModsProgress|{}|{}", completed, total_mods),
                                mod_progress,
                                "downloading_mod".to_string()
                            );
                            break;
                        } else {
                            let _ = std::fs::remove_file(&mod_path);
                            hash_retries += 1;
                            if hash_retries >= MAX_HASH_RETRIES {
                                println!("❌ Hash mismatch for {} after {} retries, marking as failed", file_name, MAX_HASH_RETRIES);
                                let mut failed = failed_mods.lock().await;
                                failed.push(serde_json::json!({
                                    "fileId": file_info.id,
                                    "fileName": file_name,
                                    "url": download_url,
                                    "error": "SHA1 hash mismatch after retries"
                                }));
                                let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                                let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                                emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_download_error".to_string());
                                break;
                            }
                            println!("⚠️ Hash mismatch for {} (attempt {}/{}), retrying...", file_name, hash_retries, MAX_HASH_RETRIES);
                            crate::utils::install_cancel::interruptible(tokio::time::sleep(HASH_RETRY_WAIT)).await.ok()?;
                            continue;
                        }
                    },
                    Err(error) if error.is::<CdnUnauthorized>() => {
                        cdn_denied.store(true, Ordering::Release);
                        return None;
                    }
                    Err(e) => {
                        let error_msg = e.to_string();
                        
                        if crate::utils::net::is_network_error_message(&error_msg) {
                            network_waits += 1;
                            if network_waits < MAX_NETWORK_WAITS {
                                println!("⚠️ Network error for {} (wait {}/{}), retrying...", file_name, network_waits, MAX_NETWORK_WAITS);
                                let done = completed_count.load(Ordering::Relaxed);
                                emit(
                                    "progress.waitingForNetwork".to_string(),
                                    start_percentage + (done as f32 / total_mods as f32) * progress_range,
                                    "waiting_for_network".to_string(),
                                );
                                crate::utils::install_cancel::interruptible(tokio::time::sleep(NETWORK_WAIT)).await.ok()?;
                                continue;
                            }
                        }
                        
                        // Fatal error
                        println!("❌ Failed to download {}: {}", file_name, e);
                        let mut failed = failed_mods.lock().await;
                        failed.push(serde_json::json!({
                            "fileId": file_info.id,
                            "fileName": file_name,
                            "url": download_url,
                            "error": error_msg
                        }));
                        if crate::utils::net::is_network_error_message(&error_msg) || error_msg.starts_with(IDLE_BUDGET_MESSAGE) {
                            retry_candidates.lock().await.push(RetryCandidate {
                                file_id: file_info.id,
                                job: RetryJob { key: file_info.id.to_string(), urls: mirrors_for(&download_url), dest: mod_path.clone() },
                                hashes: file_info.hashes.clone(),
                                is_resourcepack,
                                shader_path: shader_path.clone(),
                            });
                        }
                        
                        let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
                        let mod_progress = start_percentage + (completed as f32 / total_mods as f32) * progress_range;
                        emit(format!("progress.downloadingModsProgress|{}|{}", completed, total_mods), mod_progress, "mod_download_error".to_string());
                        break;
                    }
                }
            }
            
            Some(())
        }
    }).collect();
    
    // Execute all downloads in parallel with buffer
    let _: Vec<_> = stream::iter(download_tasks)
        .buffer_unordered(max_concurrent * 2) // Allow buffering for smoother execution
        .collect()
        .await;
    
    if cdn_denied.into_inner() {
        return Err(CdnUnauthorized.into());
    }

    crate::utils::install_cancel::check()?;

    // One last try for the mods lost to the network: by now the connection has usually come back
    let candidates = std::mem::take(&mut *retry_candidates.lock().await);
    if !candidates.is_empty() {
        println!("🔁 Retrying {} mod(s) that failed because of the network...", candidates.len());
        emit_progress("progress.waitingForNetwork".to_string(), end_percentage, "waiting_for_network".to_string());
        let hashes: std::collections::HashMap<String, Vec<FileHash>> =
            candidates.iter().map(|c| (c.job.key.clone(), c.hashes.clone())).collect();
        let extras: std::collections::HashMap<String, (i64, bool, PathBuf, PathBuf)> = candidates
            .iter()
            .map(|c| (c.job.key.clone(), (c.file_id, c.is_resourcepack, c.shader_path.clone(), c.job.dest.clone())))
            .collect();
        let jobs: Vec<RetryJob> = candidates.into_iter().map(|c| c.job).collect();
        let recovered = retry_failed_downloads(jobs, max_concurrent, move |job| {
            hashes.get(&job.key).is_some_and(|expected| verify_file_hash(&job.dest, expected))
        })
        .await?;
        if !recovered.is_empty() {
            println!("✅ {} mod(s) recovered on the final pass", recovered.len());
            let mut failed = failed_mods.lock().await;
            for key in &recovered {
                if let Some((file_id, is_resourcepack, shader_path, downloaded)) = extras.get(key) {
                    failed.retain(|f| f["fileId"].as_i64() != Some(*file_id));
                    if *is_resourcepack && is_shader_pack_async(downloaded).await {
                        if let Err(e) = move_to_shaderpacks_async(downloaded, shader_path).await {
                            println!("⚠️ Could not move shader pack {}: {}", downloaded.display(), e);
                        }
                    }
                }
            }
        }
    }

    // Extract the failed mods from Arc<Mutex>
    let result = match Arc::try_unwrap(failed_mods) {
        Ok(mutex) => mutex.into_inner(),
        Err(arc) => arc.lock().await.clone(),
    };
    
    println!("✅ Mod downloads complete! {} failed", result.len());
    
    Ok(result)
}

/// File names the install should leave in place. Unsafe ones are never downloaded, so they
/// must not reach the cleanup either, which joins these names onto the instance folders
fn expected_file_names(infos: &[ModFileInfo]) -> std::collections::HashSet<String> {
    infos
        .iter()
        .filter_map(|info| info.file_name.clone())
        .filter(|name| is_plain_file_name(name))
        .collect()
}

/// Download mods with progress tracking and return expected filenames for cleanup
/// This wraps download_mods_with_failed_tracking and also returns the set of expected filenames
/// override_filenames: Set of filenames present in the modpack's overrides folder
#[allow(clippy::too_many_arguments)]
pub async fn download_mods_with_filenames<F>(
    manifest: &CurseForgeManifest, 
    stage: &mut crate::utils::install_stage::InstallStage,
    emit_progress: F,
    start_percentage: f32,
    end_percentage: f32,
    auth_token: Option<&str>,
    anon_key: &str,
    override_filenames: &std::collections::HashSet<String>,
    max_concurrent_downloads: Option<usize>,
) -> Result<(Vec<serde_json::Value>, std::collections::HashSet<String>, std::collections::HashSet<i64>)>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    let file_ids: Vec<i64> = manifest.files.iter().map(|f| f.file_id).collect();
    
    // Fetch file info to get filenames
    emit_progress(
        "progress.fetchingModInfo".to_string(),
        start_percentage + 2.0,
        "fetching_mod_info".to_string()
    );
    
    let waiting = emit_progress.clone();
    let all_file_infos = fetch_mod_files_within_budget(&proxy_base_url(), &file_ids, auth_token, anon_key, idle_budget(), |current, total| {
        let percent = start_percentage + (current as f32 / total as f32) * 5.0;
        emit_progress(
            format!("progress.fetchingModInfoBatch|{}|{}", current, total),
            percent,
            "fetching_mod_info".to_string()
        );
    }, move || waiting("progress.waitingForNetwork".to_string(), start_percentage + 2.0, "waiting_for_network".to_string())).await?;

    // A required reference the API does not answer for cannot be downloaded nor named to the
    // player: installing without it would leave a silently incomplete pack, new or updated
    for required in manifest.files.iter().filter(|file| file.required) {
        all_file_infos.iter()
            .find(|info| info.id == required.file_id)
            .and_then(|info| info.file_name.as_deref())
            .ok_or_else(|| anyhow::anyhow!("INSTANCE_REQUIRED_FILE_MISSING: {}", required.file_id))?;
    }

    let mut reused = std::collections::BTreeMap::new();
    let mut bytes = 0u64;
    for info in &all_file_infos {
        if let (Some(name), Some(sha1)) = (
            info.file_name.as_deref().filter(|name| is_plain_file_name(name)),
            info.hashes.iter().find(|hash| hash.algo == 1).and_then(|hash| hash.value.as_deref()),
        ) {
            let folders: &[&str] = if name.to_ascii_lowercase().ends_with(".zip") {
                &["shaderpacks", "resourcepacks"]
            } else {
                &["mods"]
            };
            for folder in folders {
                let path = Path::new(folder).join(name);
                if override_filenames.contains(&path.to_string_lossy().replace('\\', "/")) {
                    continue;
                }
                if stage.source_sha1(&path)?.is_some_and(|actual| actual.eq_ignore_ascii_case(sha1)) {
                    reused.insert(info.id, path);
                    break;
                }
            }
        }
        if !reused.contains_key(&info.id) {
            bytes = bytes.saturating_add(info.file_length.unwrap_or_default());
        }
    }
    crate::launcher::check_operation_space(stage.workspace(), bytes)?;

    // Collect expected filenames for cleanup
    let expected_filenames = expected_file_names(&all_file_infos);

    println!("📋 Expected {} mod files from manifest", expected_filenames.len());
    
    // Now do the actual download using the existing function
    // Now do the actual download using the existing function, passing the already fetched infos
    let failed_mods = download_mods_with_failed_tracking(
        manifest, 
        &stage.tree,
        emit_progress, 
        start_percentage, 
        end_percentage, 
        auth_token, 
        anon_key, 
        override_filenames,
        Some(all_file_infos.clone()),
        &reused,
        max_concurrent_downloads
    ).await?;
    
    if stage.is_update() {
        for required in manifest.files.iter().filter(|file| file.required) {
            let info = all_file_infos.iter().find(|info| info.id == required.file_id)
                .ok_or_else(|| anyhow::anyhow!("INSTANCE_REQUIRED_FILE_MISSING: {}", required.file_id))?;
            let name = info.file_name.as_deref().filter(|name| is_plain_file_name(name))
                .ok_or_else(|| anyhow::anyhow!("INSTANCE_REQUIRED_FILE_MISSING: {}", info.id))?;
            let path = if let Some(path) = reused.get(&info.id) {
                path.clone()
            } else if name.to_ascii_lowercase().ends_with(".zip") {
                let shader = Path::new("shaderpacks").join(name);
                if stage.tree.join(&shader).is_file() || override_filenames.contains(&shader.to_string_lossy().replace('\\', "/")) {
                    shader
                } else {
                    Path::new("resourcepacks").join(name)
                }
            } else {
                Path::new("mods").join(name)
            };
            let sha1 = if override_filenames.contains(&path.to_string_lossy().replace('\\', "/")) {
                None
            } else {
                info.hashes.iter().find(|hash| hash.algo == 1).and_then(|hash| hash.value.clone())
            };
            stage.require(path, sha1)?;
        }
    }
    let resolved = all_file_infos.iter().filter(|info| info.file_name.is_some()).map(|info| info.id).collect();
    Ok((failed_mods, expected_filenames, resolved))
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};

    /// A proxy answer with one mod per requested file id
    fn answer_for(body: &[u8]) -> Response {
        let json: serde_json::Value = serde_json::from_slice(body).unwrap();
        let ids = json["body"]["fileIds"].as_array().unwrap();
        let data: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| serde_json::json!({ "id": id, "fileName": format!("mod-{}.jar", id) }))
            .collect();
        Response::Ok(serde_json::to_vec(&serde_json::json!({ "data": data })).unwrap())
    }

    fn first_id(body: &[u8]) -> i64 {
        let json: serde_json::Value = serde_json::from_slice(body).unwrap();
        json["body"]["fileIds"][0].as_i64().unwrap()
    }

    #[tokio::test]
    async fn a_retry_only_asks_for_the_batches_that_are_missing() {
        // 120 mods = batches of 50, 50 and 20. The second batch is refused the first time
        // (401 is not retried inside the call, so it fails the round quickly).
        let ids: Vec<i64> = (1..=120).collect();
        let server = spawn(|req| {
            if first_id(&req.body) == 51 && req.index == 1 {
                Response::Status { code: 401, retry_after: None }
            } else {
                answer_for(&req.body)
            }
        })
        .await;
        let mut cache = BatchCache::new();
        let url = server.url("/proxy");

        let first = fetch_mod_files_batch_cached(&url, &ids, &mut None, "key", &mut cache, &Activity::new(), Duration::from_secs(60), |_, _| {}).await;
        assert!(first.is_err(), "a failed batch must still fail the round");
        assert_eq!(server.requests(), 3, "round one asks for all three batches");

        let second = fetch_mod_files_batch_cached(&url, &ids, &mut None, "key", &mut cache, &Activity::new(), Duration::from_secs(60), |_, _| {}).await.unwrap();

        assert_eq!(server.requests(), 4, "round two asks only for the missing batch (it used to ask for all three again)");
        assert_eq!(second.len(), 120);
        let order: Vec<i64> = second.iter().map(|m| m.id).collect();
        assert_eq!(order, ids, "mods stay in manifest order");
    }
}

#[cfg(test)]
mod final_pass_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};
    use sha1::{Digest, Sha1};
    use std::sync::Mutex as StdMutex;

    fn sha1_hex(bytes: &[u8]) -> String {
        format!("{:x}", Sha1::digest(bytes))
    }

    fn info(id: i64, name: &str, url: &str, content: &[u8]) -> ModFileInfo {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "fileName": name,
            "downloadUrl": url,
            "hashes": [{ "value": sha1_hex(content), "algo": 1 }],
            "modId": id + 1000
        }))
        .unwrap()
    }

    fn manifest(ids: &[i64]) -> CurseForgeManifest {
        serde_json::from_value(serde_json::json!({
            "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.0.0", "primary": true }] },
            "manifestType": "minecraftModpack",
            "manifestVersion": 1,
            "name": "Test", "version": "1.0", "overrides": "overrides",
            "files": ids.iter().map(|id| serde_json::json!({ "projectID": id + 1000, "fileID": id, "required": true })).collect::<Vec<_>>()
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn mods_lost_to_a_network_cut_are_recovered_without_the_player_doing_anything() {
        let content = b"mod-bytes-1234567890".to_vec();
        let hits = std::sync::Arc::new(StdMutex::new(std::collections::HashMap::<String, usize>::new()));
        // The Wi-Fi drops for the first 8 requests of /flaky.jar (both rounds of the first pass),
        // then comes back; /ok.jar is fine all along
        let server = spawn({
            let (content, hits) = (content.clone(), hits.clone());
            move |req| {
                let n = {
                    let mut hits = hits.lock().unwrap();
                    let n = hits.entry(req.path.clone()).or_insert(0);
                    *n += 1;
                    *n
                };
                if req.path == "/flaky.jar" && n <= 8 {
                    Response::Cut { declared: content.len(), sent: content[..4].to_vec() }
                } else {
                    Response::Ok(content.clone())
                }
            }
        })
        .await;
        let instance = std::env::temp_dir().join(format!("lk-final-pass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&instance);
        let infos = vec![
            info(1, "ok.jar", &server.url("/ok.jar"), &content),
            info(2, "flaky.jar", &server.url("/flaky.jar"), &content),
        ];

        let failed = download_mods_with_failed_tracking(
            &manifest(&[1, 2]), &instance, |_, _, _| {}, 0.0, 100.0, None, "key",
            &std::collections::HashSet::new(), Some(infos), &Default::default(), Some(2),
        )
        .await
        .unwrap();

        assert!(failed.is_empty(), "the final pass should have recovered it: {:?}", failed);
        assert_eq!(std::fs::read(instance.join("mods").join("flaky.jar")).unwrap(), content);
        assert!(!instance.join("mods").join("flaky.jar.part").exists());
        let _ = std::fs::remove_dir_all(&instance);
    }

    #[tokio::test]
    async fn a_file_name_that_leaves_the_instance_is_refused_without_downloading() {
        let content = b"mod-bytes-1234567890".to_vec();
        let server = spawn({
            let content = content.clone();
            move |_| Response::Ok(content.clone())
        })
        .await;
        let root = std::env::temp_dir().join(format!("lk-cf-unsafe-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let instance = root.join("instance");
        std::fs::create_dir_all(&instance).unwrap();
        let infos = vec![info(9, "../../escaped.jar", &server.url("/x.jar"), &content)];
        assert!(expected_file_names(&infos).is_empty());

        let failed = download_mods_with_failed_tracking(
            &manifest(&[9]), &instance, |_, _, _| {}, 0.0, 100.0, None, "key",
            &std::collections::HashSet::new(), Some(infos), &Default::default(), Some(2),
        )
        .await
        .unwrap();

        assert_eq!(failed.len(), 1, "{:?}", failed);
        assert_eq!(failed[0]["error"], "UNSAFE_FILE_NAME");
        assert_eq!(server.requests(), 0, "nothing should have been downloaded");
        assert!(!root.join("escaped.jar").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_mod_that_never_comes_back_is_still_reported_as_failed() {
        let content = b"mod-bytes-1234567890".to_vec();
        let server = spawn({
            let content = content.clone();
            move |_| Response::Cut { declared: content.len(), sent: content[..4].to_vec() }
        })
        .await;
        let instance = std::env::temp_dir().join(format!("lk-final-pass-dead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&instance);
        let infos = vec![info(7, "dead.jar", &server.url("/dead.jar"), &content)];

        let failed = download_mods_with_failed_tracking(
            &manifest(&[7]), &instance, |_, _, _| {}, 0.0, 100.0, None, "key",
            &std::collections::HashSet::new(), Some(infos), &Default::default(), Some(2),
        )
        .await
        .unwrap();

        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0]["fileId"], 7);
        assert!(!instance.join("mods").join("dead.jar").exists());
        let _ = std::fs::remove_dir_all(&instance);
    }
}

#[cfg(test)]
mod tests {
    use super::is_shader_pack;
    use std::io::Write;

    fn make_zip(dir: &std::path::Path, name: &str, entries: &[&str]) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for entry in entries {
            zip.start_file(*entry, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn detects_shader_packs_by_their_shaders_folder() {
        let dir = std::env::temp_dir().join(format!("lk-shader-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shader = make_zip(&dir, "shader.zip", &["shaders/final.fsh", "shaders/lang/en_us.lang"]);
        let texture = make_zip(&dir, "pack.zip", &["pack.mcmeta", "assets/minecraft/textures/a.png"]);
        assert!(is_shader_pack(&shader));
        assert!(!is_shader_pack(&texture));
        assert!(!is_shader_pack(&dir.join("missing.zip")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod blocking_tests {
    use super::*;
    use crate::utils::ticks_during;
    use sha1::{Digest, Sha1};

    fn big_file(name: &str) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("lk_blocking_{}_{}", name, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.jar");
        let bytes = vec![7u8; 64 * 1024 * 1024];
        std::fs::write(&path, &bytes).unwrap();
        (path, format!("{:x}", Sha1::digest(&bytes)))
    }

    // On a single-threaded runtime, a hash that runs inline freezes every other task until it
    // ends (zero ticks); on the blocking pool the timer keeps firing.
    #[tokio::test(flavor = "current_thread")]
    async fn hashing_a_big_mod_does_not_freeze_the_runtime() {
        let (path, sha1) = big_file("cf");
        let hashes = vec![FileHash { value: Some(sha1), algo: 1 }];
        let (ok, ticks) = ticks_during(verify_file_hash_async(&path, &hashes)).await;
        assert!(ok, "the hash should still match");
        assert!(ticks >= 3, "the runtime was blocked while hashing (only {} ticks)", ticks);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_wrong_or_missing_hash_is_still_false() {
        let (path, _) = big_file("cf_bad");
        let wrong = vec![FileHash { value: Some("00".repeat(20)), algo: 1 }];
        assert!(!verify_file_hash_async(&path, &wrong).await);
        assert!(!verify_file_hash_async(&path.with_file_name("nope.jar"), &wrong).await);
        assert!(!verify_file_hash_async(&path, &[]).await);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

#[cfg(test)]
mod waiting_message_tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};
    use sha1::{Digest, Sha1};
    use std::sync::{Arc, Mutex as StdMutex};

    #[tokio::test]
    async fn the_player_sees_waiting_for_network_while_mods_download() {
        let content = b"mod-bytes-1234567890".to_vec();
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
        let manifest: CurseForgeManifest = serde_json::from_value(serde_json::json!({
            "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "forge-47.0.0", "primary": true }] },
            "manifestType": "minecraftModpack", "manifestVersion": 1,
            "name": "Test", "version": "1.0", "overrides": "overrides",
            "files": [{ "projectID": 1001, "fileID": 1, "required": true }]
        }))
        .unwrap();
        let info: ModFileInfo = serde_json::from_value(serde_json::json!({
            "id": 1, "fileName": "a.jar", "downloadUrl": server.url("/a.jar"),
            "hashes": [{ "value": format!("{:x}", Sha1::digest(&content)), "algo": 1 }], "modId": 1001
        }))
        .unwrap();
        let instance = std::env::temp_dir().join(format!("lk-cf-waiting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&instance);
        let events: Arc<StdMutex<Vec<(String, f32, String)>>> = Arc::default();
        let sink = events.clone();

        let failed = download_mods_with_failed_tracking(
            &manifest, &instance, move |m, p, s| sink.lock().unwrap().push((m, p, s)), 10.0, 90.0, None, "key",
            &std::collections::HashSet::new(), Some(vec![info]), &Default::default(), Some(2),
        )
        .await
        .unwrap();

        assert!(failed.is_empty(), "{:?}", failed);
        let events = events.lock().unwrap();
        // The mod recovered by itself, so the end-of-install pass (which reports at 90 %) never ran
        let waiting: Vec<_> = events.iter().filter(|(m, _, _)| m == "progress.waitingForNetwork").collect();
        assert!(!waiting.is_empty(), "no waiting-for-network message during the mod download");
        assert!(waiting.iter().all(|(_, p, s)| *p < 90.0 && s == "waiting_for_network"), "{:?}", waiting);
        let _ = std::fs::remove_dir_all(&instance);
    }
}

#[cfg(test)]
mod proxy_failure_tests {
    use super::*;
    use crate::utils::install_cancel::InstallCancel;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 19\r\nconnection: close\r\n\r\n{\"data\":[{\"id\":1}]}";
    const UNAUTHORIZED: &str = "HTTP/1.1 401 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

    /// Request N gets `responses[min(N, last)]`; records each request's headers. Empty = silence.
    fn serve(responses: &'static [&'static str]) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut silent = Vec::new();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                while !request.ends_with(b"}") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let mut log = log.lock().unwrap();
                let response = responses[log.len().min(responses.len() - 1)];
                log.push(String::from_utf8_lossy(&request).to_lowercase());
                if response.is_empty() {
                    silent.push(stream);
                } else {
                    let _ = stream.write_all(response.as_bytes());
                }
            }
        });
        (url, seen)
    }

    async fn fetch(url: &str, token: &str, budget_ms: u64) -> Result<Vec<ModFileInfo>> {
        fetch_mod_files_within_budget(url, &[1], Some(token), "anon", Duration::from_millis(budget_ms), |_, _| {}, || {}).await
    }

    #[tokio::test]
    async fn an_expired_session_is_retried_once_as_anonymous() {
        let (url, seen) = serve(&[UNAUTHORIZED, OK]);
        assert_eq!(fetch(&url, "Bearer expired", 5_000).await.unwrap().len(), 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("authorization: bearer expired"), "{}", seen[0]);
        assert!(seen[1].contains("authorization: bearer anon"), "{}", seen[1]);
    }

    #[tokio::test]
    async fn rejections_do_not_loop() {
        for (response, token, requests) in [
            (UNAUTHORIZED, "Bearer expired", 2),
            (UNAUTHORIZED, "Bearer anon", 1),
            ("HTTP/1.1 403 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", "Bearer user", 1),
        ] {
            let (url, seen) = serve(Box::leak(Box::new([response])));
            assert!(fetch(&url, token, 5_000).await.is_err());
            assert_eq!(seen.lock().unwrap().len(), requests, "{response} {token}");
        }
    }

    #[tokio::test]
    async fn retry_after_is_obeyed() {
        let (url, seen) = serve(&["HTTP/1.1 429 X\r\nretry-after: 1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", OK]);
        let started = Instant::now();
        fetch(&url, "Bearer user", 10_000).await.unwrap();
        assert!(started.elapsed() >= Duration::from_secs(1) && started.elapsed() < Duration::from_secs(2));
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_retry_after_longer_than_the_budget_is_not_waited() {
        let (url, seen) = serve(&["HTTP/1.1 429 X\r\nretry-after: 60\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"]);
        let error = fetch(&url, "Bearer user", 2_000).await.unwrap_err().to_string();
        assert_eq!(error, "Rate limit exceeded (429). Wait a few minutes and try again.");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let error = fetch(&url, "Bearer anon", 2_000).await.unwrap_err().to_string();
        assert!(error.contains("Create a LuminaKraft account"), "{error}");
    }

    #[tokio::test]
    async fn failing_or_silent_servers_stop_at_the_budget() {
        for response in ["HTTP/1.1 503 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", ""] {
            let (url, _) = serve(Box::leak(Box::new([response])));
            let started = Instant::now();
            let error = fetch(&url, "Bearer user", 700).await.unwrap_err().to_string();
            assert!(error.starts_with("Network error reaching CurseForge API"), "{error}");
            assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        }
    }

    #[tokio::test]
    async fn cancelling_is_seen_while_waiting_for_the_api() {
        let (url, _) = serve(&[""]);
        let cancel = InstallCancel::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stop.request();
        });
        let started = Instant::now();
        let error = cancel.run(fetch(&url, "Bearer user", 60_000)).await.unwrap_err();
        assert!(error.is::<Cancelled>(), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn a_rejected_certificate_is_not_retried() {
        let (url, hits) = crate::utils::tls_test_server::spawn_untrusted().await;
        let error = fetch(&url, "Bearer user", 5_000).await.unwrap_err().to_string();
        assert!(error.starts_with(crate::utils::net::CERTIFICATE_ERROR), "{error}");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
