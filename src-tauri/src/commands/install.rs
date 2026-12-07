//! Install, repair and reinstall flows and their progress reporting.

use crate::*;

/// How install progress reaches the UI. The two shapes are kept because different
/// screens listen to different event names.
#[derive(Clone, Copy)]
pub(crate) enum ProgressEvent {
    /// `modpack_progress_<id>` with the raw message and an `eta` field (install, version change, ZIP import)
    WithRawMessage,
    /// `modpack-progress-<id>` with only general/detail messages (install/update with failed mods tracking)
    MessagesOnly,
}

/// Progress callback shared by every install command
pub(crate) fn install_progress_emitter(app: tauri::AppHandle, modpack_id: String, kind: ProgressEvent) -> impl Fn(String, f32, String) + Send + Sync + Clone + 'static {
    // Keep the last valid messages so steps without one don't blank the UI
    let last_detail_message = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let last_general_message = std::sync::Arc::new(std::sync::Mutex::new("progress.installing".to_string()));

    move |message: String, percentage: f32, step: String| {
        let (general_message, detail_message) = handle_progress_message(&message, &step, &last_detail_message, &last_general_message);
        let _ = match kind {
            ProgressEvent::WithRawMessage => app.emit(&format!("modpack_progress_{}", modpack_id), serde_json::json!({
                "message": message,
                "percentage": percentage,
                "step": step,
                "generalMessage": general_message,
                "detailMessage": detail_message,
                "eta": ""
            })),
            ProgressEvent::MessagesOnly => app.emit(&format!("modpack-progress-{}", modpack_id), serde_json::json!({
                "generalMessage": general_message,
                "detailMessage": detail_message,
                "percentage": percentage,
                "step": step
            })),
        };
    }
}

/// Validate and install with the cancellable flow (install lock, Cancel button, integrity).
/// Returns the mods that could not be downloaded.
pub(crate) async fn run_install(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings, force_clean_install: bool, kind: ProgressEvent) -> anyhow::Result<Vec<serde_json::Value>> {
    if let Err(e) = launcher::validate_modpack(&modpack) {
        return Err(anyhow::anyhow!("Invalid modpack configuration: {}", e));
    }
    // The id becomes the instance folder, which a cancel deletes
    validate_modpack_id(&modpack.id).map_err(|e| anyhow::anyhow!(e))?;
    let emit_progress = install_progress_emitter(app.clone(), modpack.id.clone(), kind);
    let (notice_app, notice_id) = (app.clone(), modpack.id.clone());
    let progress = emit_progress.clone();
    let install_progress = move |message: String, percentage: f32, step: String| {
        if step != launcher::KEPT_MODIFIED_STEP {
            return progress(message, percentage, step);
        }
        let files: Vec<String> = serde_json::from_str(&message).unwrap_or_default();
        let _ = notice_app.emit("modified-files-kept", serde_json::json!({ "modpackId": notice_id, "files": files }));
    };
    let backup_enabled = settings.backup_worlds_before_update != Some(false);
    let (backup_app, backup_id, backup_progress) = (app.clone(), modpack.id.clone(), emit_progress.clone());
    let before_install = async move {
        if backup_enabled {
            backup_worlds_before_install(&backup_app, &backup_id, &backup_progress).await;
        }
    };
    launcher::install_modpack_cancellable(modpack, settings, install_progress, force_clean_install, before_install).await
}

/// Sets the flag when dropped: a cancelled install drops the backup future, and the
/// ZIP being written on the blocking thread sees the flag and stops.
pub(crate) struct StopOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Zips an existing instance's saves/ before it is updated or reinstalled.
/// A failed backup never stops the install: the player is told with
/// `world-backup-failed` and the install goes on as before.
pub(crate) async fn backup_worlds_before_install(app: &tauri::AppHandle, modpack_id: &str, emit_progress: &impl Fn(String, f32, String)) {
    let Ok(instance_dir) = filesystem::get_instance_dir(modpack_id) else { return };
    if !instance_dir.join("saves").is_dir() {
        return;
    }
    let Ok(root) = paths::launcher_root() else { return };
    emit_progress("progress.backingUpWorlds".to_string(), 2.0, "backing_up_worlds".to_string());
    let backups_dir = world_backup::backups_dir(&root, modpack_id);
    let free = launcher::free_disk_bytes(&root);
    let stop = StopOnDrop(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let stop_flag = stop.0.clone();
    let mut backup = tokio::task::spawn_blocking(move || {
        world_backup::backup_saves(&instance_dir, &backups_dir, world_backup::KEEP, &world_backup::now_stamp(), free, &stop_flag)
    });
    let outcome = tokio::select! {
        result = &mut backup => result,
        _ = crate::utils::install_cancel::interruptible(std::future::pending::<()>()) => {
            drop(stop);
            let _ = backup.await;
            return;
        }
    };
    let result = outcome.map_err(|e| anyhow::anyhow!(e.to_string())).and_then(|r| r);
    match result {
        Ok(Some(backup)) => println!("💾 Worlds backed up: {} ({} bytes)", backup.name, backup.bytes),
        Ok(None) => {}
        Err(e) => {
            eprintln!("⚠️ World backup failed for {}: {}", modpack_id, e);
            let _ = app.emit("world-backup-failed", serde_json::json!({ "modpackId": modpack_id, "error": e.to_string() }));
        }
    }
}

/// The catalog commands only download: any other value would be read as a local file, and a
/// network path (`\\host\share`) would also hand the player's Windows credentials to that host.
/// Files from disk go through `install_modpack_from_local_zip`. Empty means no ZIP at all.
fn require_web_url(url: &str) -> Result<(), String> {
    // Same test as launcher::zip_source, which is what decides between downloading and reading
    if url.is_empty() || url.starts_with("http://") || url.starts_with("https://") {
        Ok(())
    } else {
        Err(format!("INVALID_URL: the modpack address is not a web address: {}", url))
    }
}

#[tauri::command]
pub(crate) async fn install_modpack_with_minecraft(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings) -> Result<(), String> {
    require_web_url(&modpack.url_modpack_zip)?;
    run_install(app, modpack, settings, false, ProgressEvent::WithRawMessage)
        .await
        .map(|_| ())
        .map_err(|e| format!("Failed to install modpack: {}", e))
}

#[tauri::command]
pub(crate) async fn install_modpack_with_failed_tracking(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings, force_clean_install: Option<bool>) -> Result<Vec<serde_json::Value>, String> {
    require_web_url(&modpack.url_modpack_zip)?;
    run_install(app, modpack, settings, force_clean_install.unwrap_or(false), ProgressEvent::MessagesOnly)
        .await
        .map_err(|e| format!("Failed to install modpack: {}", e))
}

/// Cancel a running install/update of a modpack (the "Cancel" button)
#[tauri::command]
pub(crate) async fn cancel_install(modpack_id: String) -> Result<bool, String> {
    Ok(launcher::cancel_install(&modpack_id))
}

/// Repair Minecraft installation for an instance - ONLY reinstalls Minecraft dependencies
/// (libraries, assets, Java runtime, modloader) without touching the modpack mods.
/// This is a lightweight repair for launcher-related issues, matching Modrinth's repair behavior.
#[tauri::command]
pub(crate) async fn repair_minecraft(app: tauri::AppHandle, modpack_id: String, settings: UserSettings) -> Result<(), String> {
    let event_name = format!("modpack-progress-{modpack_id}");
    let last_detail_message = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let last_general_message = std::sync::Arc::new(std::sync::Mutex::new("progress.repairing".to_string()));
    let emit_progress = move |message: String, percentage: f32, step: String| {
        let (general_message, detail_message) =
            handle_progress_message(&message, &step, &last_detail_message, &last_general_message);
        let _ = app.emit(&event_name, serde_json::json!({
            "generalMessage": general_message,
            "detailMessage": detail_message,
            "percentage": percentage,
            "step": step
        }));
    };
    repair_minecraft_with(modpack_id, settings, emit_progress, |pack, settings, dir, progress| async move {
        minecraft::install_minecraft_with_lyceris_progress(&pack, &settings, dir, progress).await
    }).await
}

pub(crate) async fn repair_minecraft_with<P, I, F, T>(
    modpack_id: String,
    settings: UserSettings,
    progress: P,
    installer: I,
) -> Result<(), String>
where
    P: Fn(String, f32, String),
    I: FnOnce(Modpack, UserSettings, std::path::PathBuf, P) -> F,
    F: std::future::Future<Output = anyhow::Result<T>>,
{
    let _guard = launcher::InstallGuard::acquire(&modpack_id).map_err(|e| e.to_string())?;
    // Get instance metadata to know Minecraft version and modloader
    let instance_metadata = filesystem::get_instance_metadata(&modpack_id)
        .await
        .map_err(|e| format!("Failed to get instance metadata: {}", e))?
        .ok_or_else(|| format!("Instance not found: {}", modpack_id))?;
    
    // Create a minimal modpack object with the info needed for Minecraft installation
    let modpack = Modpack {
        id: modpack_id.clone(),
        name: instance_metadata.name.clone(),
        version: instance_metadata.version.clone(),
        minecraft_version: instance_metadata.minecraft_version.clone(),
        modloader: instance_metadata.modloader.clone(),
        modloader_version: instance_metadata.modloader_version.clone(),
        // These fields aren't needed for repair - use defaults
        description: String::new(),
        short_description: String::new(),
        url_modpack_zip: String::new(),
        gamemode: String::new(),
        is_new: false,
        is_active: true,
        is_coming_soon: false,
        images: Vec::new(),
        logo: String::new(),
        banner_url: String::new(),
        feature_icons: Vec::new(),
        collaborators: Vec::new(),
        youtube_embed: None,
        tiktok_embed: None,
        ip: None,
        leaderboard_path: None,
        category: None,
        file_sha256: None,
        allow_custom_mods: None,
        allow_custom_resourcepacks: None,
        custom_protected_paths: None,
    };
    
    let instance_dir = filesystem::get_instance_dir(&modpack_id)
        .map_err(|e| format!("Failed to get instance directory: {}", e))?;
    
    // Only reinstall Minecraft dependencies - does NOT touch mods
    let _minecraft_guard = launcher::shared_minecraft_guard().await.map_err(|e| e.to_string())?;
    match installer(modpack, settings, instance_dir, progress).await {
        Ok(_) => {
            println!("✅ Minecraft repair completed for instance: {}", modpack_id);
            Ok(())
        },
        Err(e) => Err(format!("Failed to repair Minecraft: {}", e)),
    }
}

pub(crate) fn handle_progress_message(
    message: &str,
    step: &str,
    last_detail_message: &Arc<Mutex<String>>,
    last_general_message: &Arc<Mutex<String>>
) -> (String, String) {
    // Handle Minecraft file downloads
    if step == "downloading_minecraft_file" || message.starts_with("progress.downloadingMinecraftFile|") {
        let file_name = if message.starts_with("progress.downloadingMinecraftFile|") {
            message.strip_prefix("progress.downloadingMinecraftFile|").unwrap_or(message)
        } else {
            message
        };
        
        let clean_file_name = if let Some(dash_pos) = file_name.find(" - ") {
            file_name[..dash_pos].trim()
        } else {
            file_name
        };
        
        let detail_msg = clean_file_name.to_string();
        
        // Update last detail message
        if let Ok(mut last) = last_detail_message.lock() {
            *last = detail_msg.clone();
        }
        
        // Keep the last general message for context
        let preserved_general = if let Ok(last) = last_general_message.lock() {
            last.clone()
        } else {
            "progress.downloadingMinecraft|Assets|".to_string()
        };
        
        return (preserved_general, detail_msg);
    }
    
    // Modpack ZIP in progress: "<done bytes>|<total bytes or 0>|<bytes per second>"
    if let Some(rest) = message.strip_prefix("progress.downloadingModpackBytes|") {
        let numbers: Vec<u64> = rest.split('|').filter_map(|part| part.parse().ok()).collect();
        if let [done, total, speed] = numbers[..] {
            let general_msg = "progress.downloadingModpackFiles".to_string();
            let detail_msg = utils::downloader::format_transfer(done, (total > 0).then_some(total), speed);
            if let Ok(mut last) = last_general_message.lock() {
                *last = general_msg.clone();
            }
            if let Ok(mut last) = last_detail_message.lock() {
                *last = detail_msg.clone();
            }
            return (general_msg, detail_msg);
        }
    }

    // Handle modpack downloads
    if message.starts_with("downloading_modpack:") {
        let parts: Vec<&str> = message.split(':').collect();
        if parts.len() == 3 {
            let current = parts[1];
            let total = parts[2];
            let general_msg = format!("progress.downloadingModpack|{}/{}", current, total);
            
            if let Ok(mut last) = last_general_message.lock() {
                *last = general_msg.clone();
            }
            
            let preserved_detail = if let Ok(last) = last_detail_message.lock() {
                last.clone()
            } else {
                "".to_string()
            };
            
            return (general_msg, preserved_detail);
        }
    }
    
    // Handle Progress: lines
    if message.starts_with("Progress:") {
        if let Some(parsed_general) = parse_progress_line(message) {
            if let Ok(mut last) = last_general_message.lock() {
                *last = parsed_general.clone();
            }
            
            let preserved_detail = if let Ok(last) = last_detail_message.lock() {
                last.clone()
            } else {
                "".to_string()
            };
            
            return (parsed_general, preserved_detail);
        }
    }
    
    // Handle mod-specific messages (mod_name, mod_completed, etc.)
    for prefix in ["mod_name:", "mod_completed:", "mod_exists:", "mod_unavailable:", "mod_error:", "mod_download_error:"] {
        if message.starts_with(prefix) {
            let file_name = message.strip_prefix(prefix).unwrap_or(message);
            let detail_msg = format!("{}:{}", prefix.trim_end_matches(':'), file_name);
            
            if let Ok(mut last) = last_detail_message.lock() {
                *last = detail_msg.clone();
            }
            
            let preserved_general = if let Ok(last) = last_general_message.lock() {
                last.clone()
            } else {
                "progress.downloadingMods".to_string()
            };
            
            return (preserved_general, detail_msg);
        }
    }
    
    // Handle step-based messages when no specific message pattern matches
    if message == "preparing_mod_downloads" || step == "preparing_mod_downloads" {
        return ("".to_string(), "".to_string());
    }
    
    // Step-based general messages
    let general = match step {
        "preparing_installation" | "verifying_modpack_config" | "configuring_minecraft" => "progress.configuringMinecraft",
        "downloading_minecraft" | "installing_minecraft" => "progress.installingMinecraft",
        "downloading_modpack" | "processing_modpack" | "processing_curseforge" | "extracting_modpack" | "reading_manifest" | "processing_overrides" => "progress.processingCurseforge",
        "updating" | "downloading_update" | "processing_update" | "updating_curseforge_mods" | 
        "replacing_mods" | "updating_configs" | "removing_old_mods" | "copying_new_mods" |
        "backing_up_minecraft" | "extracting_new_version" | "restoring_minecraft" |
        "finalizing_update" => "progress.updating",
        "downloading_mods" | "downloading_modpack_file" | "downloading_mod_file" | "preparing_mod_downloads" | 
        "mod_already_exists" | "mod_unavailable" | "mod_downloaded_verified" | "mod_hash_mismatch" | "mod_download_error" => "progress.downloadingMods",
        "finalizing" | "completed" | "curseforge_completed" | "saving_instance_config" | "finalizing_installation" => "progress.finalizing",
        _ => "progress.installing",
    };
    
    // Default: use step-based or message as general
    let general_msg = if general != "progress.installing" {
        general.to_string()
    } else {
        message.to_string()
    };
    
    if let Ok(mut last_general) = last_general_message.lock() {
        *last_general = general_msg.clone();
    }
    if let Ok(mut last_detail) = last_detail_message.lock() {
        *last_detail = "".to_string();
    }
    
    (general_msg, "".to_string())
}

/// Parse "Progress:" messages to create useful general messages
/// Example: "Progress: 3835/3855 - Java (99.48119%)" -> "Progress: Downloading Java... (3835/3855)"
/// Returns None if should keep previous message (avoids flickering)
pub(crate) fn parse_progress_line(message: &str) -> Option<String> {
    if !message.starts_with("Progress:") {
        return Some("Installing...".to_string());
    }

    // Example: "Progress: 3835/3855 - Java (99.48119%)"
    if let Some(dash_pos) = message.find(" - ") {
        let progress_part = &message[9..dash_pos].trim(); // Quitar "Progreso: "
        let after_dash = &message[dash_pos + 3..];
        
        if let Some(paren_pos) = after_dash.find(" (") {
            let component_name = &after_dash[..paren_pos];
            
            // Traducir nombres de componentes
            let translated_name = match component_name {
                "Java" | "java" => "Java",
                "Asset" | "Assets" | "asset" | "assets" => "Assets",
                "Library" | "Libraries" | "library" | "libraries" => "Librerías", 
                "Native" | "Natives" | "native" | "natives" => "Nativos",
                _ => "Archivos"
            };
            
            return Some(format!("progress.downloadingMinecraft|{}|{}", translated_name, progress_part));
        }
    }
    
    Some("progress.installingMinecraft".to_string())
}

#[tauri::command]
pub(crate) async fn install_modpack_from_local_zip(
    app: tauri::AppHandle,
    zip_path: String,
    modpack: Modpack,
    settings: UserSettings,
    // true = Reinstall of an imported modpack: reset the instance to the file's contents
    force_clean_install: Option<bool>,
) -> Result<(), String> {
    // Verify the ZIP file exists at the provided path
    if !std::path::Path::new(&zip_path).exists() {
        return Err(format!("Failed to install modpack from local ZIP: ZIP file not found at path: {}", zip_path));
    }

    // Same install flow as the other commands, reading the local ZIP instead of downloading
    let mut local_modpack = modpack;
    local_modpack.url_modpack_zip = zip_path;

    run_install(app, local_modpack, settings, force_clean_install.unwrap_or(false), ProgressEvent::WithRawMessage)
        .await
        .map(|_| ())
        .map_err(|e| format!("Failed to install modpack from local ZIP: {}", e))
}

#[derive(Clone, serde::Serialize)]
struct ZipProgress {
    current: usize,
    total: usize,
    stage: String,
    message: String,
}

/// Merge files added by hand into a modpack ZIP. The UI first copies those files into the
/// app's own temp folder; nothing outside it can be added, so the page cannot pack
/// arbitrary files of the player into a ZIP.
#[tauri::command]
pub(crate) async fn create_modpack_with_overrides(
    app_handle: tauri::AppHandle,
    original_zip_path: String,
    added_file_paths: Vec<String>,
    output_zip_path: String,
) -> Result<(), String> {
    let staging = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("temp");

    tokio::task::spawn_blocking(move || {
        let added = files_inside(&staging, &added_file_paths)?;
        filesystem::create_modpack_with_overrides(
            original_zip_path.as_ref(),
            &added,
            output_zip_path.as_ref(),
            |stage, message, current, total| {
                let _ = app_handle.emit("zip-progress", ZipProgress {
                    current,
                    total,
                    stage: stage.to_string(),
                    message: message.to_string(),
                });
            },
        )
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
    .map_err(|e| format!("Failed to create modpack with overrides: {}", e))
}

/// The real location of each path, refusing any that is not inside `folder`
fn files_inside(folder: &std::path::Path, paths: &[String]) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let folder = folder.canonicalize()?;
    paths
        .iter()
        .map(|path| {
            let real = std::path::Path::new(path).canonicalize()?;
            anyhow::ensure!(real.starts_with(&folder), "File outside the temp folder: {}", path);
            Ok(real)
        })
        .collect()
}

#[cfg(test)]
mod staged_files_tests {
    use super::files_inside;

    #[test]
    fn only_files_inside_the_folder_are_accepted() {
        let root = std::env::temp_dir().join(format!("lk-staged-{}", std::process::id()));
        let staging = root.join("temp");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("a.jar"), "a").unwrap();
        std::fs::write(root.join("secret.jar"), "s").unwrap();

        let path = |p: std::path::PathBuf| p.to_string_lossy().into_owned();
        assert!(files_inside(&staging, &[path(staging.join("a.jar"))]).is_ok());
        assert!(files_inside(&staging, &[path(root.join("secret.jar"))]).is_err());
        assert!(files_inside(&staging, &[path(staging.join("..").join("secret.jar"))]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod web_url_tests {
    use super::require_web_url;

    #[test]
    fn catalog_installs_only_take_web_addresses_or_none() {
        for url in ["", "https://cdn.example.com/pack.zip", "http://127.0.0.1:54321/pack.mrpack"] {
            assert!(require_web_url(url).is_ok(), "{url:?}");
        }
        for url in [r"\\attacker\share\pack.zip", r"C:\Users\me\pack.zip", "/etc/pack.zip", "file:///C:/pack.zip", "HTTPS://x/p.zip", " https://x/p.zip"] {
            assert!(require_web_url(url).unwrap_err().starts_with("INVALID_URL"), "{url:?}");
        }
    }
}
