use crate::{Modpack, InstanceMetadata, UserSettings, filesystem, minecraft, meta::{MetaDirectories, InstanceDirectories}};
use tauri::AppHandle;
use crate::modpack::{extract_zip, curseforge, modrinth};
use crate::utils::cleanup_temp_file;
use std::collections::HashSet;
use anyhow::{Result, anyhow};


/// Validate modpack configuration before installation
pub fn validate_modpack(modpack: &Modpack) -> Result<()> {
    // Check if mod loader is supported
    if !modpack.modloader.is_empty() && !minecraft::is_loader_supported(&modpack.modloader) {
        return Err(anyhow!("Unsupported mod loader: {}", modpack.modloader));
    }
    
    // Check if Minecraft version is supported for the mod loader
    if !modpack.modloader.is_empty()
        && !minecraft::is_version_supported(&modpack.minecraft_version, &modpack.modloader) {
            return Err(anyhow!(
                "Minecraft version {} is not supported for {} (minimum version: {})",
                modpack.minecraft_version,
                modpack.modloader,
                minecraft::get_min_forge_version()
            ));
        }
    
    // Validate that required fields are not empty
    if modpack.id.is_empty() {
        return Err(anyhow!("Modpack ID cannot be empty"));
    }

    if modpack.minecraft_version.is_empty() {
        return Err(anyhow!("Minecraft version cannot be empty"));
    }

    Ok(())
}

/// Modpack IDs with an install running. Two installs of the same modpack share the temp
/// ZIP, the extraction folder and mods/, so a second one is rejected instead of corrupting both.
fn installs_in_progress() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static INSTALLS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    INSTALLS.get_or_init(Default::default)
}

/// Removes the modpack from `installs_in_progress` when the install ends, even on error.
/// Also held by a world backup restore, so nothing installs into that instance meanwhile.
pub(crate) struct InstallGuard(String);

/// True while any modpack is being installed/updated
pub fn any_install_running() -> bool {
    installs_in_progress().lock().map(|set| !set.is_empty()).unwrap_or(true)
        // Background Temurin downloads also write into the data folder
        || crate::java_runtime::any_download_running()
}

impl InstallGuard {
    pub(crate) fn acquire(modpack_id: &str) -> Result<Self> {
        let mut set = installs_in_progress().lock().map_err(|_| anyhow!("Install lock poisoned"))?;
        if !set.insert(modpack_id.to_string()) {
            return Err(anyhow!("INSTALL_IN_PROGRESS: an install is already in progress for this modpack"));
        }
        let guard = Self(modpack_id.to_string());
        drop(set);
        // Checked after registering: the folder change checks installs after setting its
        // flag, so one of the two always sees the other
        if crate::paths::is_moving() {
            return Err(anyhow!("DATA_LOCATION_MOVING: the launcher folder is being changed"));
        }
        Ok(guard)
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = installs_in_progress().lock() {
            set.remove(&self.0);
        }
    }
}

/// Abort handles of running installs, so the player can cancel from the UI
fn install_aborts() -> &'static std::sync::Mutex<std::collections::HashMap<String, tokio::task::AbortHandle>> {
    static ABORTS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, tokio::task::AbortHandle>>> = std::sync::OnceLock::new();
    ABORTS.get_or_init(Default::default)
}

/// Same as `install_modpack_with_shared_storage`, but the install can be stopped with
/// `cancel_install`. It runs in its own task; aborting drops it at the next await, which
/// stops every download in flight and releases the install lock.
///
/// `before_install` (the world backup) runs first inside the same task: it holds the
/// install lock too, so a double click can't start two backups, and Cancel stops it.
pub async fn install_modpack_cancellable<F, B>(
    modpack: Modpack,
    settings: UserSettings,
    emit_progress: F,
    force_clean_install: bool,
    before_install: B,
) -> Result<Vec<serde_json::Value>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
    B: std::future::Future<Output = ()> + Send + 'static,
{
    let modpack_id = modpack.id.clone();
    // Take the lock BEFORE spawning and keep it until the cancel cleanup is done: checking
    // first and locking inside the task let two installs both pass the check, and the
    // rejected one then removed the abort handle of the one really running
    let _install_guard = InstallGuard::acquire(&modpack_id)?;

    // Folder of a first install: a cancel removes it, so no empty instance is left behind
    let new_instance_dir = filesystem::get_instance_dir(&modpack_id).ok().map(NewInstanceDir::before_install);
    // Marked until the install finishes: a cancelled or failed update leaves mods of two
    // versions, and the game must not start (or fail the integrity check) like that
    let incomplete_marker = new_instance_dir.as_ref().map(|dir| dir.path.join(UPDATE_INCOMPLETE_MARKER));
    if let Some(marker) = &incomplete_marker {
        if let Some(parent) = marker.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(marker, b"");
    }

    let task = tokio::spawn(async move {
        before_install.await;
        install_with_lock_held(modpack, settings, emit_progress, force_clean_install).await
    });
    if let Ok(mut aborts) = install_aborts().lock() {
        aborts.insert(modpack_id.clone(), task.abort_handle());
    }
    let result = task.await;
    if let Ok(mut aborts) = install_aborts().lock() {
        aborts.remove(&modpack_id);
    }

    if matches!(result, Ok(Ok(_))) {
        if let Some(marker) = &incomplete_marker {
            let _ = std::fs::remove_file(marker);
        }
    }

    match result {
        Ok(install_result) => install_result,
        Err(e) if e.is_cancelled() => {
            println!("🛑 Install of {} cancelled by the player", modpack_id);
            if let Some(dir) = new_instance_dir {
                // An extraction already running on a blocking thread can't be aborted and
                // may still write a moment longer; still holding the lock, nothing new
                // can start in this folder meanwhile
                tokio::task::spawn_blocking(move || dir.remove_after_cancel()).await.ok();
            }
            Err(anyhow!("INSTALL_CANCELLED"))
        }
        Err(e) => Err(anyhow!("Install task failed: {}", e)),
    }
}

/// File in the instance folder while an install or update has not finished
pub(crate) const UPDATE_INCOMPLETE_MARKER: &str = ".lk-update-incomplete";

/// True when the last install/update of this instance was cancelled or failed half way
pub(crate) fn update_incomplete(instance_dir: &std::path::Path) -> bool {
    instance_dir.join(UPDATE_INCOMPLETE_MARKER).exists()
}

/// Instance folder as it was before an install started. Only a folder that did not
/// exist yet is removed after a cancel: an update or reinstall keeps the player's
/// instance (worlds, settings) whatever happens.
struct NewInstanceDir {
    path: std::path::PathBuf,
    existed: bool,
}

impl NewInstanceDir {
    fn before_install(path: std::path::PathBuf) -> Self {
        let existed = path.exists();
        Self { path, existed }
    }

    fn remove_after_cancel(self) {
        if self.existed {
            return;
        }
        // A few tries: a cancelled extraction can still be writing files for a moment
        for attempt in 1..=5 {
            if !self.path.exists() {
                return;
            }
            match std::fs::remove_dir_all(&self.path) {
                Ok(()) if !self.path.exists() => {
                    println!("🧹 Removed the unfinished instance folder {}", self.path.display());
                    return;
                }
                Ok(()) => {}
                Err(e) if attempt == 5 => {
                    eprintln!("⚠️ Could not remove the unfinished instance folder {}: {}", self.path.display(), e);
                    return;
                }
                Err(_) => {}
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

/// Stop a running install. Returns false when nothing was running for that modpack.
pub fn cancel_install(modpack_id: &str) -> bool {
    install_aborts()
        .lock()
        .ok()
        .and_then(|aborts| aborts.get(modpack_id).cloned())
        .map(|handle| handle.abort())
        .is_some()
}

/// Where the modpack ZIP is read from. A downloaded one lives in `temp/`; a file the player
/// picked is used right where it is (copying a multi-GB pack first was pure waste). Only the
/// `temp/` path is ever deleted: `TempFileGuard` and `cleanup_temp_file` never see the player's file.
fn zip_source(url_modpack_zip: &str, temp_zip_path: &std::path::Path) -> std::path::PathBuf {
    if url_modpack_zip.starts_with("http://") || url_modpack_zip.starts_with("https://") {
        temp_zip_path.to_path_buf()
    } else {
        std::path::PathBuf::from(url_modpack_zip)
    }
}

/// Install a modpack (always uses meta storage like Modrinth)
/// Removes a temporary file when dropped
struct TempFileGuard(std::path::PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = std::fs::remove_file(&self.0);
        }
        // and the partial download kept for resuming
        let _ = std::fs::remove_file(crate::utils::downloader::part_path_for(&self.0));
    }
}

/// Minimum free space before installing: modpack ZIP + extracted copy + Minecraft/Java
pub(crate) const MIN_FREE_DISK_BYTES: u64 = 3 * 1024 * 1024 * 1024;

/// Free bytes on the disk that holds `path` (None if it can't be determined)
pub(crate) fn free_disk_bytes(path: &std::path::Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    // The data folder may not exist yet: walk up to the first existing parent
    let target = path.ancestors().find(|p| p.exists())?.canonicalize().ok()?;
    disks
        .list()
        .iter()
        .filter_map(|d| d.mount_point().canonicalize().ok().map(|m| (m, d.available_space())))
        .filter(|(mount, _)| target.starts_with(mount))
        .max_by_key(|(mount, _)| mount.as_os_str().len())
        .map(|(_, free)| free)
}

fn check_free_disk_space(path: &std::path::Path) -> Result<()> {
    match free_disk_bytes(path) {
        Some(free) if free < MIN_FREE_DISK_BYTES => Err(anyhow!(
            "Not enough disk space: {} MB free, at least {} MB needed",
            free / (1024 * 1024),
            MIN_FREE_DISK_BYTES / (1024 * 1024)
        )),
        // Unknown (unusual mount, permissions): don't block the install
        _ => Ok(()),
    }
}

/// Install without the Cancel registration (end-to-end tests)
#[cfg(test)]
pub async fn install_modpack_with_shared_storage<F>(
    modpack: Modpack,
    settings: UserSettings,
    emit_progress: F,
    force_clean_install: bool,
) -> Result<Vec<serde_json::Value>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    let _install_guard = InstallGuard::acquire(&modpack.id)?;
    install_with_lock_held(modpack, settings, emit_progress, force_clean_install).await
}

/// Stores the modpack's tier descriptor in the instance and applies the tier. Returns the
/// tier now installed (`None` when the modpack has no valid tiers) and the `tier_parked`
/// marker: the mods the launcher itself switched off. `previous_marker` is the one the
/// instance had; only what it lists is ever cleaned up or switched back on.
fn apply_installed_tier(
    instance_dir: &std::path::Path,
    descriptor_text: Option<&str>,
    previous: Option<&str>,
    previous_marker: Option<&[String]>,
) -> (Option<String>, Option<Vec<String>>) {
    use crate::modpack::tiers;
    let stored = tiers::descriptor_path(instance_dir);
    let Some(text) = descriptor_text else {
        // The new version of the pack dropped its tiers: switch back on what WE parked
        if let Some(marked) = previous_marker {
            if let Err(e) = tiers::enable_marked(instance_dir, marked) {
                eprintln!("⚠️ Could not switch parked mods back on: {}", e);
            }
        }
        let _ = std::fs::remove_file(&stored);
        return (None, None);
    };
    let descriptor = match tiers::parse_descriptor(text) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("⚠️ Ignoring the modpack's tiers: {}", e);
            let _ = std::fs::remove_file(&stored);
            return (None, previous_marker.map(<[String]>::to_vec));
        }
    };
    let tier = descriptor.choose_tier(previous);
    let kept = tiers::remove_orphans(instance_dir, &descriptor, previous_marker.unwrap_or(&[]));
    let parked_now = match tiers::apply_tier(instance_dir, &descriptor, &tier) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("⚠️ Could not apply tier '{}': {}", tier, e);
            return (None, previous_marker.map(<[String]>::to_vec));
        }
    };
    if let Err(e) = std::fs::write(&stored, text) {
        eprintln!("⚠️ Could not store the tier descriptor: {}", e);
    }
    let marker = tiers::next_marker(&descriptor, &tier, &kept, &parked_now);
    (Some(tier), Some(marker))
}

/// The install itself; the caller holds the `InstallGuard` for this modpack
async fn install_with_lock_held<F>(
    modpack: Modpack,
    settings: UserSettings,
    emit_progress: F,
    force_clean_install: bool,
) -> Result<Vec<serde_json::Value>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    // Validate URL is present for installation
    if modpack.url_modpack_zip.is_empty() {
        return Err(anyhow!("Modpack download URL cannot be empty for installation"));
    }

    let app_data_dir = crate::paths::launcher_root()?;

    // Fail early with a clear message instead of a half-written instance when the disk is full
    check_free_disk_space(&app_data_dir)?;

    // Initialize meta and instance directories
    let meta_dirs = MetaDirectories::init().await?;
    let instance_dirs = InstanceDirectories::new(&modpack.id)?;

    emit_progress("progress.initializing".to_string(), 5.0, "initializing".to_string());

    // Check if instance already exists
    let is_update = instance_dirs.instance_dir.exists();

    // Settings the player chose for this instance, kept when instance.json is rebuilt below
    let previous_metadata = if is_update {
        filesystem::get_instance_metadata(&modpack.id).await.ok().flatten()
    } else {
        None
    };

    // For updates/reinstalls, read existing metadata to get old installed files and detect if aggressive cleanup needed
    // Aggressive cleanup (disk vs manifest) happens when:
    // 1. force_clean_install=true (user explicitly wants reset via reinstall), OR
    // 2. Legacy instance (integrity.version < 2)
    let (old_installed_files, do_aggressive_cleanup) = if is_update {
        emit_progress("progress.checking".to_string(), 10.0, "checking".to_string());
        
        match filesystem::get_instance_metadata(&modpack.id).await {
            Ok(Some(existing_metadata)) => {
                // Check if this is a legacy instance (integrity version < 2)
                let is_legacy = existing_metadata.integrity
                    .as_ref()
                    .map(|i| i.version < 2)
                    .unwrap_or(true); // No integrity = legacy
                
                // Get old installed files from integrity data
                let old_files: HashSet<String> = existing_metadata.integrity
                    .as_ref()
                    .map(|i| i.file_hashes.keys().cloned().collect())
                    .unwrap_or_default();
                
                // Force aggressive cleanup for reinstall OR legacy migration
                let aggressive = force_clean_install || is_legacy;
                
                if force_clean_install {
                    println!("🔄 Reinstall mode: will perform aggressive cleanup (reset to clean state)");
                } else if is_legacy {
                    println!("🔄 Detected legacy instance (integrity v{}) - will perform migration cleanup", 
                        existing_metadata.integrity.as_ref().map(|i| i.version).unwrap_or(0));
                } else {
                    println!("📋 Update flow: {} files tracked from previous version", old_files.len());
                }
                
                (Some(old_files), aggressive)
            },
            _ => {
                println!("⚠️ Could not read existing metadata, treating as fresh install");
                (None, false)
            }
        }
    } else {
        // Fresh install - no old files, not legacy
        instance_dirs.ensure_directories().await?;
        (None, false)
    };

    emit_progress("progress.installingMinecraft".to_string(), 15.0, "installing_minecraft".to_string());

    // Install Minecraft to meta storage if not already installed
    let loader_ready = meta_dirs.is_loader_installed(&modpack.minecraft_version, &modpack.modloader, &modpack.modloader_version);
    if !meta_dirs.is_version_installed(&modpack.minecraft_version).await || !loader_ready {
        emit_progress("progress.downloadingMinecraft".to_string(), 20.0, "downloading_minecraft".to_string());
        
        // Bounded retry loop for Minecraft installation (libraries/assets).
        // Every round already retries each file (with waits, resuming cuts) and gives the files
        // lost to the network a final pass, so a few rounds are enough: more only repeated the
        // manifests and the scan of every existing file on each lap.
        const MAX_NETWORK_RETRIES: u32 = 4;
        let mut attempt: u32 = 0;
        loop {
            match minecraft::install_minecraft_with_lyceris_progress(&modpack, &settings, meta_dirs.meta_dir.clone(), {
                let emit_progress = emit_progress.clone();
                move |message: String, percentage: f32, step: String| {
                    let final_percentage = 20.0 + (percentage * 0.4); // 40% del total para Minecraft
                    emit_progress(message, final_percentage, step);
                }
            }).await {
                Ok(_) => break, // Success
                Err(e) => {
                    let error_msg = e.to_string();
                    println!("DEBUG: Minecraft Install error: {:?}", e); // Debug log

                    // Check for network error - Bounded retry
                    if crate::utils::net::is_network_error_message(&error_msg) {

                        attempt += 1;
                        if attempt >= MAX_NETWORK_RETRIES {
                            println!("❌ Max network retries ({}) exceeded installing Minecraft", MAX_NETWORK_RETRIES);
                            return Err(anyhow::anyhow!(
                                "Network error installing Minecraft after {} attempts: {}",
                                MAX_NETWORK_RETRIES, error_msg
                            ));
                        }

                        emit_progress("progress.waitingForNetwork".to_string(), 20.0, "waiting_for_network".to_string());
                        println!("⚠️ Network error installing Minecraft (attempt {}/{}), waiting...", attempt, MAX_NETWORK_RETRIES);
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                        continue;
                    }

                    return Err(e); // Fatal error
                }
            }
        }

        // Mark version as installed
        meta_dirs.mark_libraries_installed(&modpack.minecraft_version).await?;
        meta_dirs.mark_loader_installed(&modpack.minecraft_version, &modpack.modloader, &modpack.modloader_version).await?;
    } else {
        emit_progress("progress.minecraftReady".to_string(), 60.0, "minecraft_already_installed".to_string());
    }

    // Previously we created symlinks/junctions from the instance to the shared meta storage.
    // That logic has been removed: Lyceris is now configured to read libraries/assets directly
    // from the meta directory, so no additional linking or copying is necessary here.

    // Install modpack files
    emit_progress("progress.installingModpackFiles".to_string(), 70.0, "installing_modpack_files".to_string());
    
    // Variable to store recommended RAM from manifest
    // Variable to store recommended RAM from manifest
    let mut recommended_ram_from_manifest: Option<u32> = None;
    
    // Variables to store modpack processing results
    let mut zip_hash_calculated: Option<String> = None;
    let mut managed_files_set = HashSet::new();
    // Raw `luminakraft-tiers.json` from the ZIP root, if the modpack ships tiers
    let mut tier_descriptor_text: Option<String> = None;
    let (failed_mods, zip_hash) = if !modpack.url_modpack_zip.is_empty() {
        // Download and extract modpack
        let temp_zip_path = app_data_dir.join("temp").join(format!("{}.zip", modpack.id));
        std::fs::create_dir_all(temp_zip_path.parent().unwrap())?;
        // Deletes the temp ZIP however this block ends (success, error or cancel), so a
        // failed install doesn't leave hundreds of MB behind
        let _temp_zip_guard = TempFileGuard(temp_zip_path.clone());

        // Check if it's a local file path or remote URL
        let is_local_file = !modpack.url_modpack_zip.starts_with("http://") &&
                           !modpack.url_modpack_zip.starts_with("https://");

        // What the processors below read: the player's own file, or the download in temp/
        let zip_source = zip_source(&modpack.url_modpack_zip, &temp_zip_path);

        if is_local_file {
            // Used in place: just make sure it is there before the long work starts
            if !zip_source.is_file() {
                return Err(anyhow!("Modpack file not found: {}", zip_source.display()));
            }
        } else {
            // It's a remote URL, download it with retry logic
            let max_download_retries = 3;
            let mut failed_attempts = 0;
            let mut total_attempts = 0;
            let mut network_waits: u32 = 0;
            const MAX_NETWORK_WAITS: u32 = 20; // ~100s at 5s per wait
            
            loop {
                total_attempts += 1;
                
                if total_attempts > 1 {
                     // Determine message based on why we are retrying?
                     // For now just generic retry message unless we are in network wait
                     // Actually, if we just came from network wait, we might want to say "Resuming..."
                     // But emit_progress is transient.
                     
                     // Only show "Retrying" if it's NOT just a network blip that we handled silently?
                     // No, let's simple logic:
                     emit_progress(
                        format!("progress.retryingDownload|{}/{}", failed_attempts + 1, max_download_retries),
                        72.0,
                        "retrying_download".to_string()
                    );
                } else {
                    emit_progress("progress.downloadingModpackFiles".to_string(), 72.0, "downloading_modpack".to_string());
                }
                
                // Attempt download
                // Resumable: a cut connection continues the ZIP instead of starting over.
                // The bar moves with the bytes (72-78 %: 70 is "installing", 78 "verifying").
                let report = {
                    let meter = crate::utils::downloader::TransferProgress::new();
                    let emit_progress = emit_progress.clone();
                    move |done: u64, total: Option<u64>| {
                        if let Some(shot) = meter.sample(done, total) {
                            let percentage = match shot.total {
                                Some(total) if total > 0 => 72.0 + 6.0 * (shot.done.min(total) as f32 / total as f32),
                                _ => 75.0,
                            };
                            emit_progress(
                                format!("progress.downloadingModpackBytes|{}|{}|{}", shot.done, shot.total.unwrap_or(0), shot.bytes_per_s),
                                percentage,
                                "downloading_modpack".to_string(),
                            );
                        }
                    }
                };
                match crate::utils::downloader::download_file_resumable_with_progress(&modpack.url_modpack_zip, &temp_zip_path, &report).await {
                    Ok(()) => {
                        // Verify ZIP SHA256 if expected hash is provided
                        if let Some(expected_sha256) = &modpack.file_sha256 {
                            emit_progress("progress.verifyingDownload".to_string(), 78.0, "verifying_download".to_string());
                            
                            // Use spawn_blocking for CPU-intensive hashing
                            let zip_path = temp_zip_path.clone();
                            let hash_result = tokio::task::spawn_blocking(move || {
                                crate::modpack::integrity::hash_file(&zip_path)
                            }).await?;

                            match hash_result {
                                Ok(actual_sha256) => {
                                    if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
                                        // Clean up the corrupted file
                                        let _ = std::fs::remove_file(&temp_zip_path);
                                        
                                        failed_attempts += 1;
                                        if failed_attempts >= max_download_retries {
                                            return Err(anyhow!(
                                                "Corrupted download: SHA256 mismatch after {} attempts.\nExpected: {}...\nReceived: {}...",
                                                max_download_retries,
                                                &expected_sha256[..16.min(expected_sha256.len())],
                                                &actual_sha256[..16.min(actual_sha256.len())]
                                            ));
                                        }
                                        
                                        println!("⚠️ SHA256 mismatch, retrying download (attempt {}/{})", failed_attempts, max_download_retries);
                                        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
                                        continue; // Retry
                                    }
                                    println!("✅ ZIP SHA256 verified: {}...", &actual_sha256[..16.min(actual_sha256.len())]);
                                    
                                    // Store the hash to avoid re-calculating it later
                                    zip_hash_calculated = Some(actual_sha256);
                                }
                                Err(e) => {
                                    // The file was just written but can't be read back (antivirus
                                    // lock, disk error): installing it unchecked could install a
                                    // corrupted or swapped modpack
                                    let _ = std::fs::remove_file(&temp_zip_path);
                                    return Err(anyhow!("Could not verify the downloaded modpack (SHA256): {}", e));
                                }
                            }
                        }
                        break; // Download successful
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&temp_zip_path);
                        let error_msg = e.to_string();
                        println!("DEBUG: Modpack Zip Download error caught: {:?}", e); // Debug log
                        
                        // Check for network error - bounded wait
                        if crate::utils::net::is_network_error_message(&error_msg) {
                             network_waits += 1;
                             if network_waits >= MAX_NETWORK_WAITS {
                                 return Err(anyhow!("Network error: could not download the modpack after waiting ~100s for the connection: {}", e));
                             }
                             emit_progress("progress.waitingForNetwork".to_string(), 75.0, "waiting_for_network".to_string());
                             println!("⚠️ Network error downloading ZIP, waiting for connection...");
                             tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                             // Do not increment failed_attempts
                             continue;
                        }
                        
                        failed_attempts += 1;
                        if failed_attempts >= max_download_retries {
                            return Err(anyhow!("Could not download the modpack after {} attempts: {}", max_download_retries, e));
                        }
                        
                        println!("⚠️ Download failed, retrying (attempt {}/{}): {}", failed_attempts, max_download_retries, e);
                        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
                        continue; // Retry
                    }
                }
            }
        }
        
        

        // Calculate ZIP hash for integrity data if not already done
        let calculated_zip_hash = if modpack.category.as_ref().map(|c| c == "official" || c == "partner").unwrap_or(false) {
            if let Some(hash) = zip_hash_calculated {
                println!("🔐 Using already verified ZIP hash: {}...", &hash[0..8.min(hash.len())]);
                Some(hash)
            } else {
                let zip_path = zip_source.clone();
                let hash_result = tokio::task::spawn_blocking(move || {
                    crate::modpack::integrity::hash_file(&zip_path)
                }).await?;

                match hash_result {
                    Ok(hash) => {
                        println!("🔐 Calculated ZIP hash: {}...", &hash[0..8.min(hash.len())]);
                        Some(hash)
                    },
                    Err(e) => {
                        eprintln!("⚠️ Warning: Failed to calculate ZIP hash: {}", e);
                        None
                    }
                }
            }
        } else {
            None
        };

        // Check if it's a CurseForge modpack (manifest.json) or Modrinth modpack (modrinth.index.json)
        let is_modrinth_modpack = lyceris::util::extract::read_file_from_jar(&zip_source, "modrinth.index.json").is_ok();
        
        let is_curseforge_modpack = lyceris::util::extract::read_file_from_jar(&zip_source, "manifest.json").is_ok();

        let result_failed_mods = if is_modrinth_modpack {
            // Process as Modrinth modpack (.mrpack)
            emit_progress("progress.processingModrinth".to_string(), 70.0, "processing_modrinth".to_string());
            
            let (_mr_modloader, _mr_loader_version, _mr_mc_version, recommended_ram, failed_mods, managed_files) = modrinth::process_modrinth_modpack_with_failed_tracking(
                &zip_source,
                &instance_dirs.instance_dir,
                {
                    let emit_progress = emit_progress.clone();
                    move |message: String, percentage: f32, step: String| {
                        let final_percentage = 70.0 + (percentage * 0.30);
                        emit_progress(message, final_percentage, step);
                    }
                },
                modpack.category.as_deref(),
                modpack.allow_custom_mods.unwrap_or(true),
                modpack.allow_custom_resourcepacks.unwrap_or(true),
                modpack.custom_protected_paths.clone(),
                old_installed_files.clone(),
                do_aggressive_cleanup,
                settings.max_concurrent_downloads.map(|v| v as usize),
            ).await?;

            managed_files_set = managed_files;

            recommended_ram_from_manifest = recommended_ram;
            failed_mods
        } else if is_curseforge_modpack {
            // Process as CurseForge modpack
            emit_progress("progress.processingCurseforge".to_string(), 70.0, "processing_curseforge".to_string());
            
            let anon_key = settings.supabase_anon_key.as_deref().unwrap_or("").trim_matches('"');
            curseforge::downloader::set_proxy_base_url(settings.supabase_url.as_deref());
            let auth_token = if let Some(supabase_token) = &settings.supabase_access_token {
                Some(format!("Bearer {}", supabase_token))
            } else {
                Some(format!("Bearer {}", anon_key))
            };

            let (_cf_modloader, _cf_version, recommended_ram, failed_mods, managed_files) = curseforge::process_curseforge_modpack_with_failed_tracking(
                &zip_source,
                &instance_dirs.instance_dir,
                {
                    let emit_progress = emit_progress.clone();
                    move |message: String, percentage: f32, step: String| {
                        let final_percentage = 70.0 + (percentage * 0.30);
                        emit_progress(message, final_percentage, step);
                    }
                },
                auth_token.as_deref(),
                anon_key,
                modpack.category.as_deref(),
                modpack.allow_custom_mods.unwrap_or(true),
                modpack.allow_custom_resourcepacks.unwrap_or(true),
                modpack.custom_protected_paths.clone(),
                old_installed_files.clone(),
                do_aggressive_cleanup,
                settings.max_concurrent_downloads.map(|v| v as usize),
            ).await?;

            managed_files_set = managed_files;

            recommended_ram_from_manifest = recommended_ram;
            failed_mods
        } else {
            // Regular ZIP modpack (no manifest)
            emit_progress("progress.extractingModpack".to_string(), 85.0, "extracting_modpack".to_string());
            extract_zip(&zip_source, &instance_dirs.instance_dir)?;
            Vec::new()
        };
        
        tier_descriptor_text = crate::modpack::tiers::read_descriptor_text_from_zip(&zip_source);

        // Cleanup strictly AFTER processing and hashing
        cleanup_temp_file(&temp_zip_path);
        
        (result_failed_mods, calculated_zip_hash)
    } else {
        (Vec::new(), None)
    };

    // Finalization steps after modpack processing
    emit_progress("progress.savingInstanceConfig".to_string(), 96.0, "saving_instance_config".to_string());

    // Tiers: keep the player's tier across updates, otherwise start on the default one.
    // Applied BEFORE the integrity hashes so switched-off mods are not tracked as present.
    let (installed_tier, tier_parked) = apply_installed_tier(
        &instance_dirs.instance_dir,
        tier_descriptor_text.as_deref(),
        previous_metadata.as_ref().and_then(|m| m.tier.as_deref()),
        previous_metadata.as_ref().and_then(|m| m.tier_parked.as_deref()),
    );

    // Calculate integrity data (using the zip hash we calculated earlier).
    // Saved for EVERY modpack, protected or not: the file list is what the next update
    // uses to remove only the files the pack itself installed. Without it the update fell
    // back to the "legacy" cleanup and deleted the player's own mods and resource packs.
    // Launch-time verification still only runs for official/partner/protected packs.
    let integrity_data = {
        emit_progress("progress.calculatingIntegrity".to_string(), 97.0, "calculating_integrity".to_string());
        match crate::modpack::integrity::create_integrity_data_from_list(&instance_dirs.instance_dir, &managed_files_set, zip_hash) {
            Ok(data) => {
                println!("🔐 Integrity data calculated: {} files tracked", data.file_hashes.len());
                Some(data)
            }
            Err(e) => {
                eprintln!("⚠️ Warning: Failed to calculate integrity data: {}", e);
                None
            }
        }
    };

    // Save instance metadata
    let mut metadata = InstanceMetadata {
        id: modpack.id.clone(),
        name: modpack.name.clone(),
        version: modpack.version.clone(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        modloader: modpack.modloader.clone(),
        modloader_version: modpack.modloader_version.clone(),
        minecraft_version: modpack.minecraft_version.clone(),
        recommended_ram: recommended_ram_from_manifest,
        ram_allocation: Some(if recommended_ram_from_manifest.is_some() { "recommended".to_string() } else { "global".to_string() }),
        custom_ram: None,
        integrity: integrity_data,
        category: modpack.category.clone(),
        // Whether custom mods are allowed (only relevant for official/partner)
        allow_custom_mods: modpack.allow_custom_mods,
        // Whether custom resource packs are allowed (only relevant for official/partner)
        allow_custom_resourcepacks: modpack.allow_custom_resourcepacks,
        // Custom relative paths to protect from modification
        custom_protected_paths: modpack.custom_protected_paths.clone(),
        jvm_profile: None,
        java_distribution: None,
        tier: installed_tier,
        tier_parked,
    };
    if let Some(previous) = &previous_metadata {
        filesystem::carry_over_user_fields(previous, &mut metadata);
    }
    
    filesystem::save_instance_metadata(&metadata).await?;

    // Save rich modpack metadata for UI display (non-fatal if fails)
    if let Err(e) = filesystem::save_modpack_metadata(&modpack).await {
        eprintln!("⚠️  Warning: Failed to save modpack metadata cache: {}", e);
    }

    emit_progress("progress.finalizingInstallation".to_string(), 98.0, "finalizing_installation".to_string());

    // Remember which mods failed so the player can add them by hand later; only these
    // file IDs are accepted by add_verified_mods_to_instance (see manual_mods.rs)
    if let Err(e) = crate::modpack::curseforge::manual_mods::save_pending(&instance_dirs.instance_dir, &failed_mods) {
        eprintln!("⚠️ Warning: Failed to save pending manual mods list: {}", e);
    }

    emit_progress("progress.installationCompleted".to_string(), 100.0, "completed".to_string());
    if failed_mods.is_empty() {
        println!("✅ Instance installation completed successfully!");
    } else {
        println!("⚠️ Instance installation completed with {} failed mods.", failed_mods.len());
    }
    
    Ok(failed_mods)
}



/// Launch a modpack (always uses meta storage like Modrinth) with token refresh support
pub async fn launch_modpack_with_shared_storage_and_token_refresh(
    modpack: Modpack,
    settings: UserSettings,
    app: tauri::AppHandle,
) -> Result<()> {
    minecraft::launch_minecraft_with_token_refresh(modpack, settings, app).await
}

/// Get meta storage information for the UI
pub async fn get_meta_storage_info() -> Result<serde_json::Value> {
    let meta_dirs = MetaDirectories::init().await?;
    
    let total_size = meta_dirs.get_meta_size().await?;
    let minecraft_versions_count = meta_dirs.get_minecraft_versions_count().await?;
    let java_installations_count = meta_dirs.get_java_installations_count().await?;
    
    Ok(serde_json::json!({
        "total_size": total_size,
        "total_size_formatted": format_bytes(total_size),
        "meta_path": meta_dirs.meta_dir.display().to_string(),
        "minecraft_versions_count": minecraft_versions_count,
        "java_installations_count": java_installations_count
    }))
}

/// Clean up meta storage by removing unused resources
pub async fn cleanup_meta_storage() -> Result<Vec<String>> {
    // This would require analyzing what's currently in use by active instances
    // For now, just return an empty list (no cache to clear)
    Ok(Vec::new())
}

/// Return list of Minecraft versions stored in meta
pub async fn list_minecraft_versions() -> Result<Vec<String>> {
    let meta_dirs = MetaDirectories::init().await?;
    meta_dirs.get_minecraft_versions_list().await
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;
    
    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }
    
    if unit_index == 0 {
        format!("{} {}", bytes, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}

#[tauri::command]
pub async fn launch_modpack_action(
    mut modpack: Modpack,
    settings: UserSettings,
    app: AppHandle
) -> Result<(), String> {
    // Validate modpack before launching
    if let Err(e) = validate_modpack(&modpack) {
        return Err(format!("Invalid modpack configuration: {}", e));
    }
    
    // Sync security flags from DB (modpack) to instance metadata (instance.json)
    // This ensures that subsequent offline launches obey the latest permissions
    if let Ok(Some(mut metadata)) = filesystem::get_instance_metadata(&modpack.id).await {
        let mut changed = false;
        
        if let Some(new_allow_mods) = modpack.allow_custom_mods {
            if metadata.allow_custom_mods != Some(new_allow_mods) {
                metadata.allow_custom_mods = Some(new_allow_mods);
                changed = true;
            }
        } else {
             // Offline/Missing: Backfill from metadata so launcher.rs doesn't default to true
             modpack.allow_custom_mods = metadata.allow_custom_mods;
        }
        
        if let Some(new_allow_rp) = modpack.allow_custom_resourcepacks {
            if metadata.allow_custom_resourcepacks != Some(new_allow_rp) {
                metadata.allow_custom_resourcepacks = Some(new_allow_rp);
                changed = true;
            }
        } else {
             // Offline/Missing: Backfill from metadata
             modpack.allow_custom_resourcepacks = metadata.allow_custom_resourcepacks;
        }
        if changed {
             println!("🔄 Syncing security flags to instance.json: mods={:?}, rp={:?}", 
                 metadata.allow_custom_mods, metadata.allow_custom_resourcepacks);
             if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
                 println!("⚠️ Failed to save updated metadata: {}", e);
             }
        }
    }
    
    // Fallback: If metadata load failed (new install), we default to true (Some(true)) implies "allow" logic in launcher
    if modpack.allow_custom_mods.is_none() { modpack.allow_custom_mods = Some(true); }
    if modpack.allow_custom_resourcepacks.is_none() { modpack.allow_custom_resourcepacks = Some(true); }
    
    match launch_modpack_with_shared_storage_and_token_refresh(modpack, settings, app).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to launch modpack: {}", e)),
    }
}

#[cfg(test)]
mod cancel_cleanup_tests {
    use super::NewInstanceDir;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-cancel-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn cancelled_first_install_leaves_no_folder() {
        let dir = temp("fresh");
        let guard = NewInstanceDir::before_install(dir.clone());
        std::fs::create_dir_all(dir.join("mods")).unwrap(); // what the install created
        guard.remove_after_cancel();
        assert!(!dir.exists());
    }

    #[test]
    fn cancelled_update_keeps_the_players_instance() {
        let dir = temp("existing");
        std::fs::create_dir_all(dir.join("saves").join("MyWorld")).unwrap();
        let guard = NewInstanceDir::before_install(dir.clone());
        guard.remove_after_cancel();
        assert!(dir.join("saves").join("MyWorld").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod disk_tests {
    #[test]
    fn reads_free_space_of_the_temp_disk() {
        let free = super::free_disk_bytes(&std::env::temp_dir().join("lk-not-created-yet"));
        assert!(free.is_some_and(|f| f > 0), "free space: {:?}", free);
    }
}

#[cfg(test)]
mod zip_source_tests {
    use super::{zip_source, TempFileGuard};
    use std::path::Path;

    #[test]
    fn a_downloaded_pack_is_read_from_temp_and_a_picked_file_from_where_it_is() {
        let temp = Path::new("/app/temp/pack.zip");
        assert_eq!(zip_source("https://cdn.example.com/pack.zip", temp), temp);
        assert_eq!(zip_source("http://cdn.example.com/pack.zip", temp), temp);
        assert_eq!(zip_source(r"C:\Users\me\Downloads\pack.mrpack", temp), Path::new(r"C:\Users\me\Downloads\pack.mrpack"));
        assert_eq!(zip_source("/home/me/pack.zip", temp), Path::new("/home/me/pack.zip"));
    }

    #[test]
    fn cleaning_up_after_an_import_never_touches_the_players_file() {
        let dir = std::env::temp_dir().join(format!("lk-zip-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let players_file = dir.join("my-pack.mrpack");
        let temp_zip = dir.join("temp-pack.zip");
        std::fs::write(&players_file, b"the player's pack").unwrap();
        std::fs::write(&temp_zip, b"a download").unwrap();

        // What an import does: the guard owns the temp path, the processors read zip_source
        let source = zip_source(players_file.to_str().unwrap(), &temp_zip);
        {
            let _guard = TempFileGuard(temp_zip.clone());
            assert_eq!(source, players_file);
        }

        assert!(players_file.exists(), "the player's file must survive the import");
        assert!(!temp_zip.exists(), "the temp copy is removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tier_install_tests {
    use super::apply_installed_tier;
    use crate::modpack::tiers::DESCRIPTOR_FILE;

    const DESCRIPTOR: &str = r#"{ "schema": 1, "default": "high", "tiers": {
        "low":  { "disable": ["mods/shader.jar"] },
        "high": { "disable": [] } } }"#;

    fn instance(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-tier-install-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::write(dir.join("mods/shader.jar"), "x").unwrap();
        dir
    }

    fn tier_of(r: (Option<String>, Option<Vec<String>>)) -> Option<String> {
        r.0
    }

    #[test]
    fn first_install_uses_the_default_tier_and_stores_the_descriptor() {
        let dir = instance("first");
        let (tier, marker) = apply_installed_tier(&dir, Some(DESCRIPTOR), None, None);
        assert_eq!(tier.as_deref(), Some("high"));
        assert_eq!(marker, Some(vec![]));
        assert!(dir.join("mods/shader.jar").exists());
        assert!(dir.join(DESCRIPTOR_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_keeps_the_players_tier_and_the_marker() {
        let dir = instance("keep");
        let (tier, marker) = apply_installed_tier(&dir, Some(DESCRIPTOR), Some("low"), None);
        assert_eq!(tier.as_deref(), Some("low"));
        assert_eq!(marker, Some(vec!["mods/shader.jar".to_string()]));
        assert!(dir.join("mods/shader.jar.disabled").exists() && !dir.join("mods/shader.jar").exists());
        // The update re-extracts the mod; the tier is applied again over it
        std::fs::write(dir.join("mods/shader.jar"), "new").unwrap();
        let (tier, marker2) = apply_installed_tier(&dir, Some(DESCRIPTOR), Some("low"), marker.as_deref());
        assert_eq!(tier.as_deref(), Some("low"));
        assert_eq!(marker2, marker);
        assert!(!dir.join("mods/shader.jar").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_that_drops_the_descriptor_switches_only_marked_mods_back_on() {
        let dir = instance("drop");
        let (_, marker) = apply_installed_tier(&dir, Some(DESCRIPTOR), Some("low"), None);
        std::fs::write(dir.join("mods/mine.jar.disabled"), "player").unwrap(); // not ours
        assert!(dir.join("mods/shader.jar.disabled").exists());

        let (tier, marker) = apply_installed_tier(&dir, None, Some("low"), marker.as_deref());
        assert_eq!((tier, marker), (None, None));
        assert!(dir.join("mods/shader.jar").exists(), "the mod is live again");
        assert!(!dir.join("mods/shader.jar.disabled").exists());
        assert!(dir.join("mods/mine.jar.disabled").exists(), "the player's own is untouched");
        assert!(!dir.join(DESCRIPTOR_FILE).exists(), "no descriptor left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropping_the_descriptor_without_a_marker_touches_nothing() {
        let dir = instance("drop-legacy");
        std::fs::write(dir.join("mods/shader.jar.disabled"), "x").unwrap();
        assert_eq!(tier_of(apply_installed_tier(&dir, None, Some("low"), None)), None);
        assert!(dir.join("mods/shader.jar.disabled").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_removes_our_orphaned_disabled_but_not_the_players() {
        let dir = instance("orphan");
        std::fs::write(dir.join("mods/gone.jar.disabled"), "x").unwrap(); // parked by us earlier
        std::fs::write(dir.join("mods/mine.jar.disabled"), "x").unwrap(); // the player's
        let marker = vec!["mods/gone.jar".to_string(), "mods/shader.jar".to_string()];
        let (_, marker) = apply_installed_tier(&dir, Some(DESCRIPTOR), Some("low"), Some(&marker));
        assert!(!dir.join("mods/gone.jar.disabled").exists());
        assert!(dir.join("mods/mine.jar.disabled").exists());
        assert_eq!(marker, Some(vec!["mods/shader.jar".to_string()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_descriptor_is_ignored_without_touching_mods() {
        let dir = instance("broken");
        let marker = vec!["mods/shader.jar".to_string()];
        let (tier, kept) = apply_installed_tier(&dir, Some("{ not json"), Some("low"), Some(&marker));
        assert_eq!(tier, None);
        assert_eq!(kept, Some(marker), "the marker survives so a later fix still knows what is ours");
        assert!(dir.join("mods/shader.jar").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
