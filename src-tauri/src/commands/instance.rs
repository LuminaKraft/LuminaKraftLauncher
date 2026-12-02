//! Instance data: metadata, settings, files, tiers, logs and removal.

use crate::*;

#[tauri::command]
pub(crate) async fn get_instance_metadata(modpack_id: String) -> Result<Option<String>, String> {
    validate_modpack_id(&modpack_id)?;
    match filesystem::get_instance_metadata(&modpack_id).await {
        Ok(metadata) => {
            if let Some(metadata) = metadata {
                match serde_json::to_string(&metadata) {
                    Ok(json) => Ok(Some(json)),
                    Err(e) => Err(format!("Failed to serialize metadata: {}", e)),
                }
            } else {
                Ok(None)
            }
        }
        Err(e) => Err(format!("Failed to get instance metadata: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn get_cached_modpack_data(modpack_id: String) -> Result<Option<String>, String> {
    validate_modpack_id(&modpack_id)?;
    let launcher_dir = paths::launcher_root().map_err(|e| e.to_string())?;

    let meta_path = launcher_dir
        .join("meta")
        .join("modpacks")
        .join(format!("{}.json", modpack_id));

    if !meta_path.exists() {
        return Ok(None);
    }

    match std::fs::read_to_string(meta_path) {
        Ok(content) => Ok(Some(content)),
        Err(e) => Err(format!("Failed to read cached modpack data: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn update_modpack_cache_json(
    modpack_id: String,
    updates: serde_json::Value,
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    let launcher_dir = paths::launcher_root().map_err(|e| e.to_string())?;

    let meta_path = launcher_dir
        .join("meta")
        .join("modpacks")
        .join(format!("{}.json", modpack_id));

    // Read existing metadata if it exists
    let mut meta_data: serde_json::Value = if meta_path.exists() {
        match std::fs::read_to_string(&meta_path) {
            Ok(content) => match serde_json::from_str(&content) {
                Ok(data) => data,
                Err(e) => return Err(format!("Failed to parse modpack metadata: {}", e)),
            },
            Err(e) => return Err(format!("Failed to read modpack metadata: {}", e)),
        }
    } else {
        serde_json::json!({})
    };

    // Merge updates into metadata
    if let serde_json::Value::Object(ref mut map) = meta_data {
        if let serde_json::Value::Object(updates_map) = updates {
            for (key, value) in updates_map {
                map.insert(key, value);
            }
        }
    }

    // Write updated metadata
    let json_str = match serde_json::to_string_pretty(&meta_data) {
        Ok(s) => s,
        Err(e) => return Err(format!("Failed to serialize metadata: {}", e)),
    };

    match std::fs::write(&meta_path, json_str) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to write modpack metadata: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn save_modpack_metadata_json(
    modpack_id: String,
    modpack_json: String
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    let launcher_dir = paths::launcher_root().map_err(|e| e.to_string())?;

    let meta_dir = launcher_dir.join("meta").join("modpacks");

    // Create metadata directory if it doesn't exist
    std::fs::create_dir_all(&meta_dir)
        .map_err(|e| format!("Failed to create metadata directory: {}", e))?;

    let meta_path = meta_dir.join(format!("{}.json", modpack_id));

    // Write the modpack JSON to file
    std::fs::write(&meta_path, modpack_json)
        .map_err(|e| format!("Failed to save modpack metadata: {}", e))?;

    Ok(())
}

#[tauri::command]
pub(crate) async fn get_file_as_data_url(file_path: String) -> Result<String, String> {
    use std::fs;
    use std::path::Path;
    use base64::Engine;

    let path = Path::new(&file_path);

    // Validate path exists and is a file
    if !path.is_file() {
        return Err(format!("File not found: {}", file_path));
    }

    // Only images inside the launcher's own data folder: the webview must not be able
    // to read arbitrary files (SSH keys, browser data...) through this command
    let is_image = path.extension().and_then(|e| e.to_str())
        .map(|e| matches!(e.to_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
        .unwrap_or(false);
    let data_root = paths::launcher_root().ok()
        .and_then(|d| d.canonicalize().ok());
    let inside_data_root = match (path.canonicalize().ok(), data_root) {
        (Some(file), Some(root)) => file.starts_with(root),
        _ => false,
    };
    if !is_image || !inside_data_root {
        return Err("Only launcher images can be read".to_string());
    }

    // Read the file
    let data = fs::read(path)
        .map_err(|e| format!("Failed to read file: {}", e))?;

    // Determine MIME type from extension
    let mime_type = match path.extension().and_then(|ext| ext.to_str()) {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };

    // Encode to base64
    let engine = base64::engine::general_purpose::STANDARD;
    let encoded = engine.encode(&data);

    // Return data URL
    Ok(format!("data:{};base64,{}", mime_type, encoded))
}

#[tauri::command]
pub(crate) async fn update_instance_ram_settings(
    modpack_id: String,
    ram_allocation: String,
    custom_ram: Option<u32>
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    // Get existing metadata
    let mut metadata = match filesystem::get_instance_metadata(&modpack_id).await {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Err(format!("Instance {} not found", modpack_id)),
        Err(e) => return Err(format!("Failed to get instance metadata: {}", e)),
    };

    // Update RAM settings
    metadata.ram_allocation = Some(ram_allocation);
    metadata.custom_ram = custom_ram;

    // Save updated metadata
    match filesystem::save_instance_metadata(&metadata).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to save instance metadata: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn update_instance_jvm_settings(
    modpack_id: String,
    jvm_profile: Option<String>,
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    jvm_flags::validate_instance_setting(jvm_profile.as_deref()).map_err(|e| e.to_string())?;

    let mut metadata = match filesystem::get_instance_metadata(&modpack_id).await {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Err(format!("Instance {} not found", modpack_id)),
        Err(e) => return Err(format!("Failed to get instance metadata: {}", e)),
    };

    metadata.jvm_profile = jvm_profile;

    filesystem::save_instance_metadata(&metadata)
        .await
        .map_err(|e| format!("Failed to save instance metadata: {}", e))
}

/// Java distribution for one instance: "global" (or None), "mojang" or "temurin"
#[tauri::command]
pub(crate) async fn update_instance_java_settings(
    modpack_id: String,
    java_distribution: Option<String>,
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    java_runtime::validate_instance_distribution(java_distribution.as_deref()).map_err(|e| e.to_string())?;

    let mut metadata = match filesystem::get_instance_metadata(&modpack_id).await {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Err(format!("Instance {} not found", modpack_id)),
        Err(e) => return Err(format!("Failed to get instance metadata: {}", e)),
    };

    metadata.java_distribution = java_distribution;

    filesystem::save_instance_metadata(&metadata)
        .await
        .map_err(|e| format!("Failed to save instance metadata: {}", e))
}

#[tauri::command]
pub(crate) async fn save_modpack_image(
    modpack_id: String,
    image_type: String,
    image_data: Vec<u8>,
    file_name: String
) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    // A bare file name ("logo_ab12.png"), never a path, and only the two known types
    if !matches!(image_type.as_str(), "logo" | "banner")
        || std::path::Path::new(&file_name).file_name().and_then(|n| n.to_str()) != Some(file_name.as_str())
        || file_name.contains(':')
    {
        return Err(format!("Invalid image name: {} / {}", image_type, file_name));
    }
    match filesystem::save_modpack_image(&modpack_id, &image_type, image_data, &file_name).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to save modpack image: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn get_local_modpacks() -> Result<String, String> {
    match filesystem::list_instances().await {
        Ok(instances) => {
            match serde_json::to_string(&instances) {
                Ok(json) => Ok(json),
                Err(e) => Err(format!("Failed to serialize instances: {}", e)),
            }
        }
        Err(e) => Err(format!("Failed to list instances: {}", e)),
    }
}

/// Returns all instance metadata keyed by modpack id, as a JSON object.
/// Use this instead of N x get_instance_metadata when loading lists of modpacks
/// to avoid IPC round-trip storms.
#[tauri::command]
pub(crate) async fn get_all_instance_metadata() -> Result<String, String> {
    match filesystem::list_instances().await {
        Ok(instances) => {
            let map: std::collections::HashMap<String, &InstanceMetadata> =
                instances.iter().map(|m| (m.id.clone(), m)).collect();
            serde_json::to_string(&map).map_err(|e| format!("Failed to serialize metadata map: {}", e))
        }
        Err(e) => Err(format!("Failed to list instances: {}", e)),
    }
}

/// World backups of a modpack, newest first
#[tauri::command]
pub(crate) async fn list_world_backups(modpack_id: String) -> Result<Vec<world_backup::WorldBackup>, String> {
    validate_modpack_id(&modpack_id)?;
    let root = paths::launcher_root().map_err(|e| e.to_string())?;
    let dir = world_backup::backups_dir(&root, &modpack_id);
    tokio::task::spawn_blocking(move || world_backup::list_backups(&dir))
        .await
        .map_err(|e| e.to_string())
}

/// What the modpack page needs to show the tier selector
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InstanceTiers {
    tiers: Vec<modpack::tiers::TierInfo>,
    current: Option<String>,
    default: String,
}

/// Tiers of an installed modpack; `None` when it has none
#[tauri::command]
pub(crate) async fn get_instance_tiers(modpack_id: String) -> Result<Option<InstanceTiers>, String> {
    validate_modpack_id(&modpack_id)?;
    let Ok(instance_dir) = filesystem::get_instance_dir(&modpack_id) else { return Ok(None) };
    let Some(descriptor) = modpack::tiers::read_instance_descriptor(&instance_dir) else { return Ok(None) };
    let metadata = filesystem::get_instance_metadata(&modpack_id).await.map_err(|e| e.to_string())?;
    let current = metadata.and_then(|m| m.tier);
    Ok(Some(InstanceTiers {
        tiers: descriptor.infos(),
        default: descriptor.choose_tier(None),
        current,
    }))
}

/// Switch an installed modpack to another tier: renames mods, fixes the integrity data.
/// No download, no reinstall; the player's own mods and worlds are never touched.
#[tauri::command]
pub(crate) async fn set_instance_tier(modpack_id: String, tier: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    // A launch in progress has not registered its process yet but is already reading mods/
    if minecraft::any_game_running() || minecraft::any_launch_in_progress() {
        return Err("TIER_BUSY".to_string());
    }
    // Same lock as installs: no install of this modpack while its files are renamed
    let _lock = launcher::InstallGuard::acquire(&modpack_id).map_err(|_| "TIER_BUSY".to_string())?;
    let instance_dir = filesystem::get_instance_dir(&modpack_id).map_err(|e| e.to_string())?;
    let descriptor = modpack::tiers::read_instance_descriptor(&instance_dir).ok_or("TIER_UNAVAILABLE")?;
    if !descriptor.has_tier(&tier) {
        return Err("TIER_UNAVAILABLE".to_string());
    }
    let mut metadata = filesystem::get_instance_metadata(&modpack_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("TIER_UNAVAILABLE")?;
    if metadata.tier.as_deref() == Some(tier.as_str()) {
        return Ok(());
    }
    // Tier to go back to if something fails; an instance that never recorded one gets the default
    let fallback_tier = metadata.tier.clone().unwrap_or_else(|| descriptor.choose_tier(None));

    let dir = instance_dir.clone();
    let wanted = tier.clone();
    let previous_tier = fallback_tier.clone();
    let desc = descriptor.clone();
    let mut integrity = metadata.integrity.take();
    let previous_marker = metadata.tier_parked.clone().unwrap_or_default();
    let (integrity, marker) = tokio::task::spawn_blocking(move || -> anyhow::Result<(Option<modpack::integrity::IntegrityData>, Vec<String>)> {
        let parked_now = modpack::tiers::apply_tier(&dir, &desc, &wanted)?;
        if let Some(data) = integrity.as_mut() {
            if let Err(e) = modpack::integrity::sync_tier_hashes(data, &dir, &desc.paths_off(&wanted), &desc.paths_on(&wanted)) {
                // Could not re-hash: put the files back so disk and instance.json agree
                let _ = modpack::tiers::apply_tier(&dir, &desc, &previous_tier);
                return Err(e);
            }
        }
        let marker = modpack::tiers::next_marker(&desc, &wanted, &previous_marker, &parked_now);
        Ok((integrity, marker))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    // Hashing can take seconds: read instance.json again so a RAM or JVM change made
    // meanwhile is not overwritten with the copy read before
    let mut metadata = match filesystem::get_instance_metadata(&modpack_id).await {
        Ok(Some(fresh)) => fresh,
        _ => metadata,
    };
    metadata.integrity = integrity;
    metadata.tier = Some(tier);
    metadata.tier_parked = Some(marker);
    if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
        // Metadata not saved: put the files back as they were so both agree
        let _ = modpack::tiers::apply_tier(&instance_dir, &descriptor, &fallback_tier);
        return Err(e.to_string());
    }
    Ok(())
}

/// Puts a backup back in saves/. The current worlds are kept as saves.before-restore-<date>.
#[tauri::command]
pub(crate) async fn restore_world_backup(modpack_id: String, name: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    if !world_backup::is_backup_name(&name) {
        return Err("WORLD_BACKUP_INVALID_NAME".to_string());
    }
    if minecraft::any_game_running() || launcher::any_install_running() {
        return Err("WORLD_BACKUP_BUSY".to_string());
    }
    // Holds the install lock: no install of this modpack and no folder change meanwhile
    let _lock = launcher::InstallGuard::acquire(&modpack_id).map_err(|_| "WORLD_BACKUP_BUSY".to_string())?;
    let instance_dir = filesystem::get_instance_dir(&modpack_id).map_err(|e| e.to_string())?;
    let root = paths::launcher_root().map_err(|e| e.to_string())?;
    let backups_dir = world_backup::backups_dir(&root, &modpack_id);
    tokio::task::spawn_blocking(move || {
        world_backup::restore_backup(&instance_dir, &backups_dir, &name, &world_backup::now_stamp())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn delete_instance(modpack_id: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    match filesystem::delete_instance(&modpack_id).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to delete instance: {}", e)),
    }
}

/// Manifest of a modpack file picked by the player, read without loading the whole file
#[tauri::command]
pub(crate) async fn read_modpack_manifest(file_path: String) -> Result<modpack::ManifestText, String> {
    tokio::task::spawn_blocking(move || modpack::read_manifest_text(std::path::Path::new(&file_path)))
        .await
        .map_err(|e| format!("Manifest task failed: {}", e))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn read_instance_log(modpack_id: String) -> Result<String, String> {
    validate_modpack_id(&modpack_id)?;
    let instance_dir = filesystem::get_instance_dir(&modpack_id)
        .map_err(|e| format!("Failed to get instance directory: {}", e))?;

    let log_path = instance_dir.join("logs").join("latest.log");

    if !log_path.exists() {
        return Err("Log file not found".to_string());
    }

    match std::fs::read_to_string(log_path) {
        Ok(content) => Ok(content),
        Err(e) => Err(format!("Failed to read log file: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn get_instance_file_paths(modpack_id: String) -> Result<Vec<String>, String> {
    validate_modpack_id(&modpack_id)?;
    let instance_dir = filesystem::get_instance_dir(&modpack_id)
        .map_err(|_| "Instance not found".to_string())?;

    let mut paths = std::collections::HashSet::new();

    fn walk(dir: &std::path::Path, base: &std::path::Path, paths: &mut std::collections::HashSet<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.file_name().map(|n| n == "instance.json").unwrap_or(false) { continue; }
                if let Ok(rel) = path.strip_prefix(base) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    paths.insert(rel_str);
                    if path.is_dir() { walk(&path, base, paths); }
                }
            }
        }
    }

    walk(&instance_dir, &instance_dir, &mut paths);
    let mut result: Vec<String> = paths.into_iter().collect();
    result.sort();
    Ok(result)
}

/// Takes the install lock before an instance is deleted. `REMOVE_BUSY` while it is being
/// installed, restored, launched or played: deleting then leaves half an instance behind
fn lock_for_removal(modpack_id: &str) -> Result<launcher::InstallGuard, String> {
    let lock = launcher::InstallGuard::acquire(modpack_id).map_err(|e| {
        let message = e.to_string();
        if message.starts_with("INSTALL_IN_PROGRESS") { "REMOVE_BUSY".to_string() } else { message }
    })?;
    if minecraft::is_launch_in_progress(modpack_id) || minecraft::is_game_running(modpack_id) {
        return Err("REMOVE_BUSY".to_string());
    }
    Ok(lock)
}

#[tauri::command]
pub(crate) async fn remove_modpack(modpack_id: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    let _lock = lock_for_removal(&modpack_id)?;
    match filesystem::remove_modpack_completely(&modpack_id).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to remove modpack: {}", e))
    }
}

#[tauri::command]
pub(crate) async fn open_instance_folder(modpack_id: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    let app_data_dir = paths::launcher_root().map_err(|e| e.to_string())?;
    
    let instance_dir = app_data_dir
        .join("instances")
        .join(&modpack_id);
    
    if !instance_dir.exists() {
        return Err("Instance not found".to_string());
    }
    
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
            .arg(&instance_dir)
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg(&instance_dir)
            .spawn()
    } else {
        std::process::Command::new("xdg-open")
            .arg(&instance_dir)
            .spawn()
    };
    
    match result {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Could not open the folder: {}", e))
    }
}

#[tauri::command]
pub(crate) async fn stop_instance(app: tauri::AppHandle, instance_id: String) -> Result<(), String> {
    validate_modpack_id(&instance_id)?;
    // Emit event that instance is stopping
    let _ = app.emit(&format!("minecraft-stopping-{}", instance_id), serde_json::json!({}));
    
    match crate::minecraft::stop_instance_process(&instance_id).await {
        Ok(_) => {
            // Remove from RUNNING_PROCS and emit stopped event
            {
                let mut map_guard = crate::minecraft::RUNNING_PROCS.lock().unwrap();
                map_guard.remove(&instance_id);
            }
            let _ = app.emit(&format!("minecraft-exited-{}", instance_id), serde_json::json!({}));
            crate::tray::on_game_exited(&app, &instance_id);
            Ok(())
        },
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub(crate) async fn add_mods_to_instance(modpack_id: String, file_paths: Vec<String>) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    use std::path::PathBuf;

    // Convert String paths to PathBuf
    let paths: Vec<PathBuf> = file_paths.into_iter().map(PathBuf::from).collect();

    match filesystem::add_mods_to_instance(&modpack_id, paths).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to add mods to instance: {}", e)),
    }
}

/// Install jars the player picked for mods that failed to download, after checking
/// each one is byte-identical to the official CurseForge file
#[tauri::command]
pub(crate) async fn add_verified_mods_to_instance(
    modpack_id: String,
    uploads: Vec<modpack::curseforge::manual_mods::ManualModUpload>,
    supabase_access_token: Option<String>,
    supabase_anon_key: String,
) -> Result<usize, String> {
    let anon_key = supabase_anon_key.trim_matches('"').to_string();
    let auth_token = Some(format!("Bearer {}", supabase_access_token.as_deref().unwrap_or(&anon_key)));
    modpack::curseforge::manual_mods::add_verified_mods(&modpack_id, uploads, auth_token.as_deref(), &anon_key)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod removal_lock_tests {
    use super::lock_for_removal;

    #[test]
    fn an_instance_being_installed_cannot_be_removed() {
        let id = "removal-lock-test";
        let install = crate::launcher::InstallGuard::acquire(id).unwrap();
        assert_eq!(lock_for_removal(id).err().as_deref(), Some("REMOVE_BUSY"));
        drop(install);
        assert!(lock_for_removal(id).is_ok());
    }
}
