// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Manager, Emitter};
use serde::{Deserialize, Serialize};
use anyhow::Result;
use std::sync::{Arc, Mutex};

mod launcher;
mod meta;
mod filesystem;
mod minecraft;
mod modpack;
mod utils;
mod oauth;
mod secure_store;
mod virustotal;
mod paths;
mod preflight;
mod parallel_download;
mod tray;
mod discord_presence;
mod share_log;
mod jvm_flags;
mod java_runtime;
mod log_batch;
mod world_backup;
#[cfg(test)]
mod e2e_tests;
#[cfg_attr(debug_assertions, allow(dead_code))] // init() only runs in release builds
mod log_file;

use crate::launcher::launch_modpack_action;

/// Validate modpack_id is safe to use in filesystem paths
/// Rejects path traversal attempts and separators
fn validate_modpack_id(modpack_id: &str) -> Result<(), String> {
    if modpack_id.is_empty()
        || modpack_id.contains("..")
        || modpack_id.contains('/')
        || modpack_id.contains('\\')
        // "C:" makes join() replace the whole instances path on Windows
        || modpack_id.contains(':')
        || modpack_id.contains('\0')
        || modpack_id.starts_with('.')
    {
        return Err(format!("Invalid modpack_id: {}", modpack_id));
    }
    Ok(())
}

/// Helper function for serde default values


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Modpack {
    pub id: String,
    #[serde(alias = "nombre")] // Accept both "name" and "nombre" from JSON
    pub name: String,
    #[serde(alias = "descripcion")] // Accept both "description" and "descripcion" from JSON
    pub description: String,
    #[serde(rename = "shortDescription", default)]
    pub short_description: String,
    pub version: String,
    #[serde(rename = "minecraftVersion")]
    pub minecraft_version: String,
    pub modloader: String,
    #[serde(rename = "modloaderVersion")]
    pub modloader_version: String,
    #[serde(rename = "urlModpackZip")]
    pub url_modpack_zip: String,
    #[serde(default)]
    pub gamemode: String,
    #[serde(rename = "isNew", default)]
    pub is_new: bool,
    #[serde(rename = "isActive", default)]
    pub is_active: bool,
    #[serde(rename = "isComingSoon", default)]
    pub is_coming_soon: bool,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub logo: String,
    #[serde(rename = "backgroundImage", alias = "banner_url", alias = "bannerUrl", default)]
    pub banner_url: String,
    #[serde(rename = "featureIcons", default)]
    pub feature_icons: Vec<String>,
    #[serde(default)]
    pub collaborators: Vec<Collaborator>,
    #[serde(rename = "youtubeEmbed", default)]
    pub youtube_embed: Option<String>,
    #[serde(rename = "tiktokEmbed", default)]
    pub tiktok_embed: Option<String>,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(rename = "leaderboardPath", default)]
    pub leaderboard_path: Option<String>,
    /// Modpack category: "official" | "partner" | "community" | None (imported)
    /// Used to determine cleanup behavior and integrity verification
    #[serde(default)]
    pub category: Option<String>,
    /// Expected SHA256 hash of the modpack ZIP file (from server)
    /// Used to verify download integrity
    #[serde(rename = "fileSha256", default)]
    pub file_sha256: Option<String>,
    /// Whether custom mods are allowed for this modpack
    /// If false, aggressive cleanup removes user-added mods
    #[serde(rename = "allowCustomMods")]
    pub allow_custom_mods: Option<bool>,
    /// Whether custom resource packs are allowed for this modpack
    /// If false, aggressive cleanup removes user-added resource packs
    #[serde(rename = "allowCustomResourcepacks")]
    pub allow_custom_resourcepacks: Option<bool>,
    /// Custom relative paths to protect from modification
    #[serde(rename = "customProtectedPaths")]
    pub custom_protected_paths: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Collaborator {
    pub name: String,
    pub logo: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MicrosoftAccount {
    pub xuid: String,
    pub exp: u64,
    pub uuid: String,
    pub username: String,
    #[serde(rename = "accessToken")]
    pub access_token: String,
    #[serde(rename = "refreshToken")]
    pub refresh_token: String,
    #[serde(rename = "clientId")]
    pub client_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UserSettings {
    pub username: String,
    #[serde(rename = "allocatedRam")]
    pub allocated_ram: u32,
    #[serde(default)]
    pub language: String,
    #[serde(rename = "authMethod")]
    pub auth_method: String, // "offline" or "microsoft"
    #[serde(rename = "microsoftAccount")]
    pub microsoft_account: Option<MicrosoftAccount>,
    #[serde(rename = "clientToken")]
    pub client_token: Option<String>,
    #[serde(rename = "supabaseAccessToken")]
    pub supabase_access_token: Option<String>,
    #[serde(rename = "enablePrereleases", default)]
    pub enable_prereleases: bool,
    #[serde(rename = "enableAnimations", default)]
    pub enable_animations: bool,
    #[serde(rename = "supabaseAnonKey")]
    pub supabase_anon_key: Option<String>,
    /// Supabase project URL the CurseForge proxy lives in (local stack in dev); production URL when absent.
    #[serde(rename = "supabaseUrl", default)]
    pub supabase_url: Option<String>,
    #[serde(rename = "maxConcurrentDownloads")]
    pub max_concurrent_downloads: Option<u32>,
    #[serde(rename = "maxConcurrentWrites")]
    pub max_concurrent_writes: Option<u32>,
    /// Java performance profile: "off" | "low" | "balanced" | "high" (missing = off)
    #[serde(rename = "jvmProfile", default, skip_serializing_if = "Option::is_none")]
    pub jvm_profile: Option<String>,
    /// Java distribution: "mojang" (default) or "temurin" (Eclipse Temurin, downloaded on demand)
    #[serde(rename = "javaDistribution", default, skip_serializing_if = "Option::is_none")]
    pub java_distribution: Option<String>,
    /// Zip the worlds (saves/) before an update or reinstall (missing = on)
    #[serde(rename = "backupWorldsBeforeUpdate", default, skip_serializing_if = "Option::is_none")]
    pub backup_worlds_before_update: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstanceMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "installedAt")]
    pub installed_at: String,
    pub modloader: String,
    #[serde(rename = "modloaderVersion")]
    pub modloader_version: String,
    #[serde(rename = "minecraftVersion")]
    pub minecraft_version: String,
    #[serde(rename = "recommendedRam", skip_serializing_if = "Option::is_none")]
    pub recommended_ram: Option<u32>, // Recommended RAM in MB from manifest.json
    #[serde(rename = "ramAllocation", skip_serializing_if = "Option::is_none")]
    pub ram_allocation: Option<String>, // "curseforge" | "recommended" | "custom" | "global"
    #[serde(rename = "customRam", skip_serializing_if = "Option::is_none")]
    pub custom_ram: Option<u32>, // Custom RAM in MB (only used when ramAllocation is "custom")
    /// Integrity data for anti-cheat verification (official/partner modpacks)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity: Option<modpack::integrity::IntegrityData>,
    /// Modpack category for determining verification behavior
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Whether custom mods are allowed (only relevant for official/partner)
    #[serde(rename = "allowCustomMods")]
    pub allow_custom_mods: Option<bool>,
    /// Whether custom resource packs are allowed (only relevant for official/partner)
    #[serde(rename = "allowCustomResourcepacks")]
    pub allow_custom_resourcepacks: Option<bool>,
    /// Custom relative paths to protect from modification
    #[serde(rename = "customProtectedPaths")]
    pub custom_protected_paths: Option<Vec<String>>,
    /// Java performance profile for this instance: "global" or a profile (missing = global)
    #[serde(rename = "jvmProfile", default, skip_serializing_if = "Option::is_none")]
    pub jvm_profile: Option<String>,
    /// Java distribution for this instance: "global", "mojang" or "temurin" (missing = global)
    #[serde(rename = "javaDistribution", default, skip_serializing_if = "Option::is_none")]
    pub java_distribution: Option<String>,
    /// Installed tier ("gama": "low" | "medium" | "high") of a modpack that ships a
    /// `luminakraft-tiers.json`; missing = the modpack has no tiers. Not the JVM profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Mods the launcher itself switched off for the tier, as live paths (`mods/x.jar`; the
    /// parked file is `x.jar.disabled`). Only these `.disabled` files are ever cleaned up or
    /// switched back on. Missing (older instance.json) = nothing is known, nothing is deleted.
    #[serde(rename = "tierParked", default, skip_serializing_if = "Option::is_none")]
    pub tier_parked: Option<Vec<String>>,
}

#[tauri::command]
async fn get_instance_metadata(modpack_id: String) -> Result<Option<String>, String> {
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
async fn get_cached_modpack_data(modpack_id: String) -> Result<Option<String>, String> {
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
async fn update_modpack_cache_json(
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
async fn save_modpack_metadata_json(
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
async fn get_file_as_data_url(file_path: String) -> Result<String, String> {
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
async fn update_instance_ram_settings(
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
async fn update_instance_jvm_settings(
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
async fn update_instance_java_settings(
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

/// `<data>/meta/java_temurin`, without creating anything
fn temurin_root() -> Result<std::path::PathBuf, String> {
    Ok(paths::launcher_root()
        .map_err(|e| e.to_string())?
        .join(meta::META_FOLDER_NAME)
        .join(meta::TEMURIN_FOLDER_NAME))
}

#[tauri::command]
async fn get_java_runtime_info() -> Result<java_runtime::JavaRuntimeInfo, String> {
    let root = temurin_root()?;
    let installed = tokio::task::spawn_blocking(move || java_runtime::installed_runtimes(&root))
        .await
        .map_err(|e| e.to_string())?;
    Ok(java_runtime::JavaRuntimeInfo { installed, downloading: java_runtime::downloading() })
}

/// Deletes the downloaded Temurin runtimes; returns the bytes freed.
/// "BUSY" while a game runs, a launch is starting or a Java download is in progress.
#[tauri::command]
async fn remove_java_runtimes() -> Result<u64, String> {
    if minecraft::any_game_running() || minecraft::any_launch_in_progress() || java_runtime::any_download_running() {
        return Err("BUSY".to_string());
    }
    let root = temurin_root()?;
    let (bytes, renamed) = tokio::task::spawn_blocking(move || java_runtime::mark_for_removal(&root))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    // Renamed already, so launches use the standard Java; delete in the background
    // (anything an antivirus keeps locked is retried at the next start)
    tokio::task::spawn_blocking(move || java_runtime::remove_paths(&renamed));
    Ok(bytes)
}

#[tauri::command]
async fn save_modpack_image(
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
async fn get_local_modpacks() -> Result<String, String> {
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
async fn get_all_instance_metadata() -> Result<String, String> {
    match filesystem::list_instances().await {
        Ok(instances) => {
            let map: std::collections::HashMap<String, &InstanceMetadata> =
                instances.iter().map(|m| (m.id.clone(), m)).collect();
            serde_json::to_string(&map).map_err(|e| format!("Failed to serialize metadata map: {}", e))
        }
        Err(e) => Err(format!("Failed to list instances: {}", e)),
    }
}

/// How install progress reaches the UI. The two shapes are kept because different
/// screens listen to different event names.
#[derive(Clone, Copy)]
enum ProgressEvent {
    /// `modpack_progress_<id>` with the raw message and an `eta` field (install, version change, ZIP import)
    WithRawMessage,
    /// `modpack-progress-<id>` with only general/detail messages (install/update with failed mods tracking)
    MessagesOnly,
}

/// Progress callback shared by every install command
fn install_progress_emitter(app: tauri::AppHandle, modpack_id: String, kind: ProgressEvent) -> impl Fn(String, f32, String) + Send + Sync + Clone + 'static {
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
async fn run_install(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings, force_clean_install: bool, kind: ProgressEvent) -> anyhow::Result<Vec<serde_json::Value>> {
    if let Err(e) = launcher::validate_modpack(&modpack) {
        return Err(anyhow::anyhow!("Invalid modpack configuration: {}", e));
    }
    // The id becomes the instance folder, which a cancel deletes
    validate_modpack_id(&modpack.id).map_err(|e| anyhow::anyhow!(e))?;
    let emit_progress = install_progress_emitter(app.clone(), modpack.id.clone(), kind);
    let backup_enabled = settings.backup_worlds_before_update != Some(false);
    let (backup_app, backup_id, backup_progress) = (app.clone(), modpack.id.clone(), emit_progress.clone());
    let before_install = async move {
        if backup_enabled {
            backup_worlds_before_install(&backup_app, &backup_id, &backup_progress).await;
        }
    };
    launcher::install_modpack_cancellable(modpack, settings, emit_progress, force_clean_install, before_install).await
}

/// Sets the flag when dropped: a cancelled install drops the backup future, and the
/// ZIP being written on the blocking thread sees the flag and stops.
struct StopOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Zips an existing instance's saves/ before it is updated or reinstalled.
/// A failed backup never stops the install: the player is told with
/// `world-backup-failed` and the install goes on as before.
async fn backup_worlds_before_install(app: &tauri::AppHandle, modpack_id: &str, emit_progress: &impl Fn(String, f32, String)) {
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
    let result = tokio::task::spawn_blocking(move || {
        world_backup::backup_saves(&instance_dir, &backups_dir, world_backup::KEEP, &world_backup::now_stamp(), free, &stop_flag)
    })
    .await
    .map_err(|e| anyhow::anyhow!(e.to_string()))
    .and_then(|r| r);
    match result {
        Ok(Some(backup)) => println!("💾 Worlds backed up: {} ({} bytes)", backup.name, backup.bytes),
        Ok(None) => {}
        Err(e) => {
            eprintln!("⚠️ World backup failed for {}: {}", modpack_id, e);
            let _ = app.emit("world-backup-failed", serde_json::json!({ "modpackId": modpack_id, "error": e.to_string() }));
        }
    }
}

/// World backups of a modpack, newest first
#[tauri::command]
async fn list_world_backups(modpack_id: String) -> Result<Vec<world_backup::WorldBackup>, String> {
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
struct InstanceTiers {
    tiers: Vec<modpack::tiers::TierInfo>,
    current: Option<String>,
    default: String,
}

/// Tiers of an installed modpack; `None` when it has none
#[tauri::command]
async fn get_instance_tiers(modpack_id: String) -> Result<Option<InstanceTiers>, String> {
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
async fn set_instance_tier(modpack_id: String, tier: String) -> Result<(), String> {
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
async fn restore_world_backup(modpack_id: String, name: String) -> Result<(), String> {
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
async fn install_modpack_with_minecraft(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings) -> Result<(), String> {
    run_install(app, modpack, settings, false, ProgressEvent::WithRawMessage)
        .await
        .map(|_| ())
        .map_err(|e| format!("Failed to install modpack: {}", e))
}

#[tauri::command]
async fn install_modpack_with_failed_tracking(app: tauri::AppHandle, modpack: Modpack, settings: UserSettings, force_clean_install: Option<bool>) -> Result<Vec<serde_json::Value>, String> {
    run_install(app, modpack, settings, force_clean_install.unwrap_or(false), ProgressEvent::MessagesOnly)
        .await
        .map_err(|e| format!("Failed to install modpack: {}", e))
}

/// Cancel a running install/update of a modpack (the "Cancel" button)
#[tauri::command]
async fn cancel_install(modpack_id: String) -> Result<bool, String> {
    Ok(launcher::cancel_install(&modpack_id))
}

/// Repair Minecraft installation for an instance - ONLY reinstalls Minecraft dependencies
/// (libraries, assets, Java runtime, modloader) without touching the modpack mods.
/// This is a lightweight repair for launcher-related issues, matching Modrinth's repair behavior.
#[tauri::command]
async fn repair_minecraft(app: tauri::AppHandle, modpack_id: String, settings: UserSettings) -> Result<(), String> {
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
    
    // Create progress emitter
    let emit_progress = {
        let app = app.clone();
        let modpack_id = modpack_id.clone();
        
        let last_detail_message = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let last_general_message = std::sync::Arc::new(std::sync::Mutex::new("progress.repairing".to_string()));
        
        move |message: String, percentage: f32, step: String| {
            let (general_message, detail_message) = handle_progress_message(&message, &step, &last_detail_message, &last_general_message);
            
            let _ = app.emit(&format!("modpack-progress-{}", modpack_id), serde_json::json!({
                "generalMessage": general_message,
                "detailMessage": detail_message,
                "percentage": percentage,
                "step": step
            }));
        }
    };
    
    // Only reinstall Minecraft dependencies - does NOT touch mods
    match minecraft::install_minecraft_with_lyceris_progress(&modpack, &settings, instance_dir, emit_progress).await {
        Ok(_) => {
            println!("✅ Minecraft repair completed for instance: {}", modpack_id);
            Ok(())
        },
        Err(e) => Err(format!("Failed to repair Minecraft: {}", e)),
    }
}






/// Issue returned when a modpack that must be verified has no integrity data
const MISSING_INTEGRITY_ISSUE: &str = "Missing integrity data: repair the modpack";

/// Category to verify with: the server's (authoritative) when known, else the local one.
/// `instance.json` can be edited, so turning "official" into "community" there must not
/// switch the check off while the launcher knows better.
fn effective_category(server: Option<&str>, local: Option<&str>) -> Option<String> {
    match server {
        Some(c @ ("official" | "partner" | "community")) => Some(c.to_string()),
        _ => local.map(str::to_string),
    }
}

/// Verify instance integrity before launching (anti-cheat for official/partner modpacks).
/// Not a real anti-cheat: the signing key ships with the launcher. It catches accidental
/// changes and makes casual tampering harder.
/// Returns: { "isValid": bool, "issues": string[], "outdated"?: bool }
/// - expected_zip_sha256: optional SHA256 from server (Supabase modpack_versions.file_sha256)
/// - override_*: the server's values (category and permissions), preferred over instance.json
#[tauri::command]
async fn verify_instance_integrity(
    modpack_id: String,
    expected_zip_sha256: Option<String>,
    override_allow_custom_mods: Option<bool>,
    override_allow_custom_resourcepacks: Option<bool>,
    override_category: Option<String>,
) -> Result<serde_json::Value, String> {
    use modpack::integrity::format_issues;
    
    println!("🔐 Verifying integrity for instance: {}", modpack_id);
    
    // Load metadata
    let mut metadata = filesystem::get_instance_metadata(&modpack_id).await
        .map_err(|e| format!("Failed to load instance metadata: {}", e))?
        .ok_or_else(|| format!("Instance {} not found", modpack_id))?;
        
    // Determine if protection is enabled by checking override flags first, then metadata
    // If any protection flag is explicitly set to false, we should verify integrity
    let has_protection = override_allow_custom_mods == Some(false)
        || override_allow_custom_resourcepacks == Some(false)
        || metadata.allow_custom_mods == Some(false)
        || metadata.allow_custom_resourcepacks == Some(false)
        || !modpack::integrity::sanitize_protected_paths(&metadata.custom_protected_paths).is_empty();
    
    // If it's a community/imported modpack AND has no protection enabled, skip verification
    // But if protection is enabled, verify regardless of category
    let category = effective_category(override_category.as_deref(), metadata.category.as_deref());
    let is_managed_category = matches!(category.as_deref(), Some("official" | "partner"));
    if category != metadata.category {
        println!("🔄 Syncing category from the server to instance.json: {:?}", category);
        metadata.category = category;
        if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
            println!("⚠️ Failed to save the category during verification: {}", e);
        }
    }
        
    if !is_managed_category && !has_protection {
        println!("🔓 Skipping integrity check for unprotected community modpack");
        return Ok(serde_json::json!({
            "isValid": true,
            "issues": [],
            "reason": "Community modpack with no protection - no verification required"
        }));
    }
    
    println!("🔒 Protection is enabled or managed modpack - proceeding with integrity verification");
    
    let instance_dir = filesystem::get_instance_dir(&modpack_id)
        .map_err(|e| format!("Failed to get instance directory: {}", e))?;
    
    let mut all_issues: Vec<String> = Vec::new();
    
    // Check if we have integrity data
    match &metadata.integrity {
        Some(integrity_data) => {
            // First, verify ZIP SHA256 against server if available
            if let Some(ref server_sha256) = expected_zip_sha256 {
                if let Some(ref local_sha256) = integrity_data.zip_sha256 {
                    if !local_sha256.eq_ignore_ascii_case(server_sha256) {
                        // Outdated install, not tampering: report it on its own so the UI asks
                        // the player to update instead of showing the anti-cheat/repair message
                        return Ok(serde_json::json!({
                            "isValid": false,
                            "outdated": true,
                            "issues": [format!(
                                "Modpack version does not match the server (installed: {}..., server: {}...)",
                                &local_sha256[..12.min(local_sha256.len())],
                                &server_sha256[..12.min(server_sha256.len())]
                            )],
                            "migrated": false
                        }));
                    }
                }
                // If no local SHA256, user installed before this feature - skip this check
            }
            
            // Determine effective allow flags: Override (Authoritative) > Metadata (Local)
            let mut changed = false;

            let effective_allow_mods = if let Some(ov) = override_allow_custom_mods {
                // If metadata is None (old instance), we treat it as default=true.
                // If it differs, we update it.
                if Some(ov) != metadata.allow_custom_mods {
                    metadata.allow_custom_mods = Some(ov);
                    changed = true;
                }
                ov
            } else {
                metadata.allow_custom_mods.unwrap_or(true)
            };

            let effective_allow_resourcepacks = if let Some(ov) = override_allow_custom_resourcepacks {
                if Some(ov) != metadata.allow_custom_resourcepacks {
                    metadata.allow_custom_resourcepacks = Some(ov);
                    changed = true;
                }
                ov
            } else {
                metadata.allow_custom_resourcepacks.unwrap_or(true)
            };

            if changed {
                 println!("🔄 Syncing security flags to instance.json: mods={:?}, rp={:?}", 
                     metadata.allow_custom_mods, metadata.allow_custom_resourcepacks);
                 if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
                     println!("⚠️ Failed to save updated metadata during verification: {}", e);
                 }
            }

            // Nothing left to check when every category is open. Allowing custom mods
            // alone no longer skips resourcepacks or protected paths (verify_integrity
            // ignores only what is allowed).
            let has_protected_paths = !modpack::integrity::sanitize_protected_paths(&metadata.custom_protected_paths).is_empty();
            if effective_allow_mods && effective_allow_resourcepacks && !has_protected_paths {
                println!("🔓 Skipping strict integrity check because custom files are allowed");
                return Ok(serde_json::json!({
                    "isValid": true,
                    "issues": [],
                    "reason": "Custom mods allowed - skipping strict verification",
                    "migrated": false
                }));
            }
            // Hashing every mod must not run on (and block) an async runtime thread
            let result = modpack::integrity::verify_integrity_off_thread(
                instance_dir.clone(),
                integrity_data.clone(),
                effective_allow_mods,
                effective_allow_resourcepacks,
                metadata.custom_protected_paths.clone(),
            )
            .await;
            
            if !result.is_valid {
                all_issues.extend(format_issues(&result.issues));
            }
            
            if all_issues.is_empty() {
                Ok(serde_json::json!({
                    "isValid": true,
                    "issues": [],
                    "migrated": false
                }))
            } else {
                Ok(serde_json::json!({
                    "isValid": false,
                    "issues": all_issues,
                    "migrated": false
                }))
            }
        }
        None => {
            // A modpack that must be verified but has no integrity data: it was deleted
            // from instance.json, or the install could not compute it. Recomputing it here
            // (as before) accepted whatever was in mods/ at that moment, extra mods
            // included, so a repair reinstalls the modpack's own files instead.
            println!("⛔ {} has no integrity data: asking for a repair", modpack_id);
            Ok(serde_json::json!({
                "isValid": false,
                "issues": [MISSING_INTEGRITY_ISSUE],
            }))
        }
    }
}

#[tauri::command]
async fn delete_instance(modpack_id: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    match filesystem::delete_instance(&modpack_id).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to delete instance: {}", e)),
    }
}

#[tauri::command]
async fn get_launcher_version() -> Result<String, String> {
    Ok(env!("CARGO_PKG_VERSION").to_string())
}

#[tauri::command]
async fn get_platform() -> Result<String, String> {
    let platform = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    Ok(platform.to_string())
}

#[tauri::command]
async fn get_system_memory() -> Result<u64, String> {
    Ok(total_memory_bytes())
}

/// Total RAM in bytes. Only memory is refreshed: new_all() would also enumerate every process.
pub fn total_memory_bytes() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.total_memory()
}

#[tauri::command]
async fn get_supported_loaders() -> Result<Vec<String>, String> {
    Ok(minecraft::get_supported_loaders().iter().map(|s| s.to_string()).collect())
}

#[tauri::command]
async fn validate_modpack_config(modpack: Modpack) -> Result<bool, String> {
    match launcher::validate_modpack(&modpack) {
        Ok(_) => Ok(true),
        Err(_) => Ok(false), // Return false instead of error for validation check
    }
}

#[tauri::command]
async fn check_instance_needs_update(modpack: Modpack) -> Result<bool, String> {
    match filesystem::get_instance_metadata(&modpack.id).await {
        Ok(Some(metadata)) => {
            Ok(minecraft::check_instance_needs_update(&modpack, &metadata).await)
        }
        Ok(None) => Ok(true), // No instance exists, needs "update" (install)
        Err(e) => Err(format!("Failed to check instance metadata: {}", e)),
    }
}

/// Manifest of a modpack file picked by the player, read without loading the whole file
#[tauri::command]
async fn read_modpack_manifest(file_path: String) -> Result<modpack::ManifestText, String> {
    tokio::task::spawn_blocking(move || modpack::read_manifest_text(std::path::Path::new(&file_path)))
        .await
        .map_err(|e| format!("Manifest task failed: {}", e))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn read_instance_log(modpack_id: String) -> Result<String, String> {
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
async fn get_instance_file_paths(modpack_id: String) -> Result<Vec<String>, String> {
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

/// Open the folder with launcher.log / launcher.old.log so players can send them to support
#[tauri::command]
async fn open_logs_folder(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = log_file::logs_dir().ok_or("Could not find the logs folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("Failed to open logs folder: {}", e))
}

#[tauri::command]
async fn open_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    // Only web links: other schemes (file:, ms-settings:, custom protocol handlers)
    // could run programs on the player's PC
    if !is_safe_external_url(&url) {
        return Err(format!("Refusing to open non-web URL: {}", url));
    }
    match app.opener().open_url(url, None::<&str>) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to open URL: {}", e)),
    }
}

/// Where the launcher data lives now, the default, and what the next start will use
#[tauri::command]
async fn get_data_location() -> Result<paths::DataLocation, String> {
    paths::describe().map_err(|e| e.to_string())
}

/// Change the data folder (None = back to the default). Copies the current data
/// first; the frontend restarts the launcher right after. Refused while playing,
/// launching, installing, downloading Java or restoring a world backup, and nothing of
/// that can start until the restart.
#[tauri::command]
async fn set_data_location(path: Option<String>) -> Result<u64, String> {
    // Flag first, then look: anything that registers after this sees the flag
    let guard = paths::MoveGuard::acquire().map_err(|e| e.to_string())?;
    if launcher::any_install_running() || minecraft::any_game_running() || minecraft::any_launch_in_progress() {
        return Err("DATA_LOCATION_BUSY: close the game and wait for installs to finish".to_string());
    }
    let copied = tokio::task::spawn_blocking(move || paths::change_root(path.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    guard.keep_until_restart();
    Ok(copied)
}

/// The data folder for this run (the frontend builds image paths from it)
#[tauri::command]
async fn get_launcher_data_dir_path() -> Result<String, String> {
    paths::launcher_root()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

fn is_safe_external_url(url: &str) -> bool {
    let lower = url.trim().to_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

#[tauri::command]
async fn focus_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.set_focus()
            .map_err(|e| format!("Failed to focus window: {}", e))?;
        window.show()
            .map_err(|e| format!("Failed to show window: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
async fn create_microsoft_auth_link() -> Result<String, String> {
    match lyceris::auth::microsoft::create_link() {
        Ok(url) => Ok(url),
        Err(e) => Err(format!("Failed to create Microsoft auth link: {}", e)),
    }
}

/// HTTP client for the Microsoft sign-in calls. `Client::new()` has no timeouts at all, so a
/// network that accepts the connection and then goes silent left the login waiting forever.
/// The read timeout is per read (idle), not a cap on the whole sign-in chain.
/// Not covered: lyceris builds its own client for the last profile request
/// (`get_profile`), which keeps having no timeout.
fn auth_client() -> reqwest::Client {
    auth_client_with(std::time::Duration::from_secs(10), std::time::Duration::from_secs(30))
}

fn auth_client_with(connect: std::time::Duration, read: std::time::Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(connect)
        .read_timeout(read)
        .build()
        // Only fails when the TLS backend cannot start; fall back to the old behaviour
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[tauri::command]
async fn authenticate_microsoft(code: String) -> Result<MicrosoftAccount, String> {
    let client = auth_client();
    match lyceris::auth::microsoft::authenticate(code, &client).await {
        Ok(account) => Ok(MicrosoftAccount {
            xuid: account.xuid,
            exp: account.exp,
            uuid: account.uuid,
            username: account.username,
            access_token: account.access_token,
            refresh_token: account.refresh_token,
            client_id: account.client_id,
        }),
        Err(e) => Err(format!("Failed to authenticate with Microsoft: {}", e)),
    }
}

#[tauri::command]
async fn refresh_microsoft_token(refresh_token: String) -> Result<MicrosoftAccount, String> {
    let client = auth_client();
    match lyceris::auth::microsoft::refresh(refresh_token, &client).await {
        Ok(account) => Ok(MicrosoftAccount {
            xuid: account.xuid,
            exp: account.exp,
            uuid: account.uuid,
            username: account.username,
            access_token: account.access_token,
            refresh_token: account.refresh_token,
            client_id: account.client_id,
        }),
        Err(e) => Err(format!("Failed to refresh Microsoft token: {}", e)),
    }
}

#[tauri::command]
async fn validate_microsoft_token(exp: u64) -> Result<bool, String> {
    Ok(lyceris::auth::microsoft::validate(exp))
}

#[tauri::command]
async fn open_microsoft_auth_modal(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::{WebviewWindowBuilder, WebviewUrl};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    
    // Create Microsoft auth URL
    let auth_url = match lyceris::auth::microsoft::create_link() {
        Ok(url) => url,
        Err(e) => return Err(format!("Failed to create auth URL: {}", e)),
    };

    // Store the result
    let result = Arc::new(Mutex::new(None::<Result<String, String>>));

    // Create a new webview window for authentication
    let auth_window = WebviewWindowBuilder::new(
        &app,
        "microsoft-auth",
        WebviewUrl::External(auth_url.parse().map_err(|e| format!("Invalid URL: {}", e))?),
    )
    .title("Microsoft Authentication")
    .inner_size(600.0, 800.0)
    .center()
    .resizable(true)
    .minimizable(false)
    .maximizable(true)
    .always_on_top(false)
    .build()
    .map_err(|e| format!("Failed to create auth window: {}", e))?;


    
    // Monitor the window URL directly using a polling approach
    let result_check = Arc::clone(&result);
    let window_check = auth_window.clone();
    
    tokio::spawn(async move {
        loop {
            // Get current URL from the window
            if let Ok(current_url) = window_check.url() {
                let url_str = current_url.as_str();
                
                // Check if URL is the redirect URL or contains auth parameters
                if url_str.contains("code=") || url_str.contains("error=") || url_str.contains("login.live.com/oauth20_desktop.srf") {
                    let mut found_code = None;
                    let mut found_error = None;
                    
                    for (key, value) in current_url.query_pairs() {
                        if key == "code" {
                            found_code = Some(value.into_owned());
                        } else if key == "error" {
                            found_error = Some(value.into_owned());
                        }
                    }

                    if let Some(code) = found_code {
                        if let Ok(mut result_guard) = result_check.lock() {
                            *result_guard = Some(Ok(code));
                        }
                        let _ = window_check.close();
                        break;
                    } else if let Some(error) = found_error {
                        if let Ok(mut result_guard) = result_check.lock() {
                            *result_guard = Some(Err(format!("Microsoft authentication error: {}", error)));
                        }
                        let _ = window_check.close();
                        break;
                    }
                }
            }
            
            // Check if window is still visible
            if !window_check.is_visible().unwrap_or(false) {
                break;
            }
            
            // Wait 100ms before next check
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });

    // Wait for the result with timeout
    let start_time = std::time::Instant::now();
    let timeout = Duration::from_secs(300); // 5 minutes timeout

    loop {
        // Check if we have a result
        if let Ok(result_guard) = result.lock() {
            if let Some(auth_result) = result_guard.as_ref() {
                return auth_result.clone();
            }
        }

        // Check for timeout
        if start_time.elapsed() > timeout {
            let _ = auth_window.close();
            return Err("Authentication timeout".to_string());
        }

        // Check if window is still open
        if !auth_window.is_visible().unwrap_or(false) {
            return Err("Authentication window was closed".to_string());
        }

        // Wait a bit before checking again
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tauri::command]
async fn remove_modpack(modpack_id: String) -> Result<(), String> {
    validate_modpack_id(&modpack_id)?;
    match filesystem::remove_modpack_completely(&modpack_id).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to remove modpack: {}", e))
    }
}

#[tauri::command]
async fn open_instance_folder(modpack_id: String) -> Result<(), String> {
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
async fn get_meta_storage_info() -> Result<String, String> {
    match launcher::get_meta_storage_info().await {
        Ok(info) => Ok(serde_json::to_string(&info).unwrap()),
        Err(e) => Err(format!("Failed to get meta storage info: {}", e)),
    }
}

#[tauri::command]
async fn cleanup_meta_storage() -> Result<Vec<String>, String> {
    match launcher::cleanup_meta_storage().await {
        Ok(items) => Ok(items),
        Err(e) => Err(format!("Failed to cleanup meta storage: {}", e)),
    }
}

#[tauri::command]
async fn stop_instance(app: tauri::AppHandle, instance_id: String) -> Result<(), String> {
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

/// Handle progress message parsing and return (general_message, detail_message)
fn handle_progress_message(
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
fn parse_progress_line(message: &str) -> Option<String> {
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
async fn list_minecraft_versions() -> Result<Vec<String>, String> {
    launcher::list_minecraft_versions()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_refreshed_microsoft_token(app: tauri::AppHandle, refreshed_account: MicrosoftAccount) -> Result<(), String> {
    // Emit an event to notify the frontend about the refreshed token
    let _ = app.emit("microsoft-token-refreshed", serde_json::json!({
        "xuid": refreshed_account.xuid,
        "exp": refreshed_account.exp,
        "uuid": refreshed_account.uuid,
        "username": refreshed_account.username,
        "accessToken": refreshed_account.access_token,
        "refreshToken": refreshed_account.refresh_token,
        "clientId": refreshed_account.client_id
    }));

    Ok(())
}

#[tauri::command]
async fn add_mods_to_instance(modpack_id: String, file_paths: Vec<String>) -> Result<(), String> {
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
async fn add_verified_mods_to_instance(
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

#[tauri::command]
async fn install_modpack_from_local_zip(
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



#[tauri::command]
async fn create_modpack_with_overrides(
    original_zip_bytes: Vec<u8>,
    original_zip_name: String,
    uploaded_files: Vec<(String, Vec<u8>)>, // (filename, bytes)
    output_zip_path: String,
    app_handle: tauri::AppHandle
) -> Result<(), String> {
    use std::path::PathBuf;
    use std::fs;
    use std::io::Write;

    // Run in a blocking task to avoid blocking the main thread
    tokio::task::spawn_blocking(move || {
        // Use a runtime handle for the async operation
        tokio::runtime::Handle::current().block_on(async {
            use anyhow::anyhow;

            // Write files to temp directory
            let temp_dir = dirs::cache_dir()
                .ok_or_else(|| anyhow!("Could not get cache directory"))?
                .join("LKLauncher")
                .join("temp")
                .join("modpack_merge");

            fs::create_dir_all(&temp_dir)?;

            // Write original ZIP
            let original_zip_path = temp_dir.join(&original_zip_name);
            let mut original_file = fs::File::create(&original_zip_path)?;
            original_file.write_all(&original_zip_bytes)?;

            // Write uploaded files
            let mut uploaded_paths = Vec::new();
            for (filename, bytes) in uploaded_files {
                let file_path = temp_dir.join(&filename);
                let mut file = fs::File::create(&file_path)?;
                file.write_all(&bytes)?;
                uploaded_paths.push(file_path);
            }

            let output_path = PathBuf::from(output_zip_path);

            // Create the modpack with overrides
            let result = filesystem::create_modpack_with_overrides(
                original_zip_path,
                uploaded_paths,
                output_path,
                Some(app_handle)
            ).await;

            // Clean up temp directory after creating the modpack
            utils::cleanup::cleanup_temp_dir(&temp_dir);

            result
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
    .map_err(|e| format!("Failed to create modpack with overrides: {}", e))
}

#[allow(unused_must_use)]
fn main() {
    // Release builds have no console: keep stdout/stderr in logs/launcher.log
    #[cfg(not(debug_assertions))]
    log_file::init();
    log_panics_with_time();

    // Linux graphics/display server compatibility setup must run BEFORE Tauri/GTK init
    // Prefer Wayland with automatic fallback to X11, and disable fragile DMABUF path.
    // Also provide a safe software rendering fallback on X11.
    #[cfg(target_os = "linux")]
    {
        use std::env;

        // If the user didn't force a backend, prefer Wayland but allow fallback to X11
        if env::var("GDK_BACKEND").is_err() {
            env::set_var("GDK_BACKEND", "wayland,x11");
        }

        // Force GTK scene renderer to OpenGL for better compatibility on Wayland (avoids Vulkan issues)
        if env::var("GSK_RENDERER").is_err() {
            env::set_var("GSK_RENDERER", "gl");
        }

        // Disable WebKitGTK DMABUF hardware path which can fail with GBM on some drivers
        if env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
            env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }

        // If running under X11 (no Wayland), provide a software rendering fallback to avoid GBM errors
        let is_wayland = env::var("WAYLAND_DISPLAY").is_ok();
        let is_x11 = !is_wayland && env::var("DISPLAY").is_ok();
        if is_x11 && env::var("LIBGL_ALWAYS_SOFTWARE").is_err() {
            env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
        }

        // Log what we decided for easier support/debugging
        eprintln!(
            "[Linux gfx] GDK_BACKEND={:?} GSK_RENDERER={:?} WEBKIT_DISABLE_DMABUF_RENDERER={:?} LIBGL_ALWAYS_SOFTWARE={:?}",
            env::var("GDK_BACKEND").ok(),
            env::var("GSK_RENDERER").ok(),
            env::var("WEBKIT_DISABLE_DMABUF_RENDERER").ok(),
            env::var("LIBGL_ALWAYS_SOFTWARE").ok()
        );

        if !is_wayland && !is_x11 {
            eprintln!("[Linux gfx] Warning: No display server detected (neither WAYLAND_DISPLAY nor DISPLAY set)");
        }
    }

    tauri::Builder::default()
        .manage(oauth::OAuthServerState::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_http::init())
        .invoke_handler(tauri::generate_handler![
            secure_store::secure_store_set,
            get_data_location,
            preflight::preflight_check,
            set_data_location,
            get_launcher_data_dir_path,
            secure_store::secure_store_get,
            secure_store::secure_store_delete,
            virustotal::vt_has_key,
            virustotal::vt_lookup,
            virustotal::vt_upload,
            virustotal::vt_poll,

            get_instance_metadata,
            get_cached_modpack_data,
            update_modpack_cache_json,
            save_modpack_metadata_json,
            get_file_as_data_url,
            update_instance_ram_settings,
            update_instance_jvm_settings,
            update_instance_java_settings,
            list_world_backups,
            restore_world_backup,
            get_instance_tiers,
            set_instance_tier,
            get_java_runtime_info,
            remove_java_runtimes,
            get_local_modpacks,
            get_all_instance_metadata,
            install_modpack_with_minecraft,
            install_modpack_with_failed_tracking,
            repair_minecraft,
            launch_modpack_action,
            verify_instance_integrity,
            delete_instance,
            get_launcher_version,
            get_platform,
            get_supported_loaders,
            get_system_memory,
            validate_modpack_config,
            check_instance_needs_update,
            read_modpack_manifest,
            open_url,
            focus_window,
            create_microsoft_auth_link,
            authenticate_microsoft,
            refresh_microsoft_token,
            validate_microsoft_token,
            open_microsoft_auth_modal,
            remove_modpack,
            open_instance_folder,
            get_meta_storage_info,
            cleanup_meta_storage,
            list_minecraft_versions,
            update_refreshed_microsoft_token,
            stop_instance,
            add_mods_to_instance,
            add_verified_mods_to_instance,
            open_logs_folder,
            cancel_install,
            create_modpack_with_overrides,
            install_modpack_from_local_zip,
            save_modpack_image,
            read_instance_log,
            get_instance_file_paths,
            oauth::start_oauth_server,
            oauth::stop_oauth_server,
            tray::hide_to_tray_for_game,
            discord_presence::discord_presence_set,
            discord_presence::discord_presence_clear,
            share_log::share_instance_log,
            share_log::preview_shared_log,
            share_log::redact_log_text,
            share_log::preview_launcher_log,
            share_log::share_launcher_log,
            share_log::copy_launcher_log,
        ])
        .setup(|app| {
            // Initialize app data directory
            if let Err(e) = std::fs::create_dir_all(
                app.path()
                    .app_data_dir()
                    .expect("Failed to get app data dir")
                    .join("instances")
            ) {
                eprintln!("Failed to create instances directory: {}", e);
            }

            // Migrate old caches/modpacks to new meta/modpacks location
            if let Err(e) = filesystem::migrate_caches_to_meta() {
                eprintln!("Failed to migrate caches to meta: {}", e);
            }

            if let Err(e) = tray::init(app.handle()) {
                eprintln!("Failed to create tray icon: {}", e);
            }

            // Half-downloaded or pending-delete Temurin folders from a previous session
            if let Ok(root) = temurin_root() {
                if root.exists() {
                    tauri::async_runtime::spawn_blocking(move || java_runtime::cleanup_leftovers(&root));
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_app, event| {
            // Say in launcher.log why the launcher closes, so "it closed by itself" can be explained
            let why = match &event {
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { .. }, .. } => {
                    format!("window '{}' close requested", label)
                }
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => {
                    format!("window '{}' destroyed", label)
                }
                tauri::RunEvent::ExitRequested { code, .. } => exit_requested_reason(*code),
                tauri::RunEvent::Exit => "launcher exiting".to_string(),
                _ => return,
            };
            println!("{}", lifecycle_log_line(&why));
        });
}

/// `code` is None when Tauri closes on its own (no window left) and Some when the
/// app asked to exit (e.g. `exit(0)` from the frontend after installing an update).
fn exit_requested_reason(code: Option<i32>) -> String {
    match code {
        None => "exit requested: no window left open".to_string(),
        Some(code) => format!("exit requested by the app (code {})", code),
    }
}

/// Timestamped line for launcher.log about the app's lifecycle (closing, panics)
fn lifecycle_log_line(what: &str) -> String {
    format!("🚪 [{}] {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), what)
}

/// A panic is printed by Rust without a time; add one so it lines up with the rest of the log
fn log_panics_with_time() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("{}", lifecycle_log_line("panic"));
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn auth_client_gives_up_on_a_server_that_never_answers() {
        use tokio::io::AsyncReadExt;
        use crate::auth_client_with;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Accepts the connection, reads the request and then stays silent
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        });
        let client = auth_client_with(
            std::time::Duration::from_secs(2),
            std::time::Duration::from_millis(300),
        );
        let started = std::time::Instant::now();
        let result = client.get(format!("http://{}/", addr)).send().await;
        let err = result.expect_err("a silent server must end in an error");
        assert!(err.is_timeout(), "expected a timeout, got: {err}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    use super::validate_modpack_id;

    #[test]
    fn modpack_download_progress_shows_megabytes_and_speed_without_translation() {
        use std::sync::{Arc, Mutex};
        let detail = Arc::new(Mutex::new(String::new()));
        let general = Arc::new(Mutex::new("progress.installing".to_string()));
        let mb = 1024 * 1024u64;

        let (general_msg, detail_msg) = super::handle_progress_message(
            &format!("progress.downloadingModpackBytes|{}|{}|{}", 12 * mb, 48 * mb, 2 * mb),
            "downloading_modpack",
            &detail,
            &general,
        );

        assert_eq!(general_msg, "progress.downloadingModpackFiles");
        assert_eq!(detail_msg, "12.0 / 48.0 MB · 2.0 MB/s");
        assert_eq!(*detail.lock().unwrap(), detail_msg, "later steps without a detail keep showing it");

        // A garbled message must not panic or invent numbers
        let (g, _) = super::handle_progress_message("progress.downloadingModpackBytes|abc", "x", &detail, &general);
        assert_ne!(g, "progress.downloadingModpackFiles");
    }

    #[test]
    fn exit_log_tells_a_closed_window_from_an_app_exit() {
        assert_eq!(super::exit_requested_reason(None), "exit requested: no window left open");
        assert_eq!(super::exit_requested_reason(Some(0)), "exit requested by the app (code 0)");
        let line = super::lifecycle_log_line("launcher exiting");
        assert!(line.starts_with("🚪 [") && line.ends_with("] launcher exiting"), "{}", line);
    }

    #[test]
    fn accepts_safe_ids() {
        assert!(validate_modpack_id("luminapack").is_ok());
        assert!(validate_modpack_id("crucismc-2024-spring").is_ok());
        assert!(validate_modpack_id("550e8400-e29b-41d4-a716-446655440000").is_ok());
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(validate_modpack_id("..").is_err());
        assert!(validate_modpack_id("../etc").is_err());
        assert!(validate_modpack_id("foo/../bar").is_err());
    }

    #[test]
    fn rejects_separators() {
        assert!(validate_modpack_id("foo/bar").is_err());
        assert!(validate_modpack_id("foo\\bar").is_err());
    }

    #[test]
    fn rejects_dangerous_prefixes_and_empty() {
        assert!(validate_modpack_id("").is_err());
        assert!(validate_modpack_id(".hidden").is_err());
        assert!(validate_modpack_id("foo\0bar").is_err());
        assert!(validate_modpack_id("C:").is_err());
        assert!(validate_modpack_id("C:evil").is_err());
    }

    #[tokio::test]
    async fn instance_log_and_file_list_reject_unsafe_ids() {
        for id in ["..", "../etc", "foo/bar", "foo\\bar", ""] {
            let err = super::read_instance_log(id.to_string()).await.unwrap_err();
            assert!(err.starts_with("Invalid modpack_id"), "{id:?}: {err}");
            let err = super::get_instance_file_paths(id.to_string()).await.unwrap_err();
            assert!(err.starts_with("Invalid modpack_id"), "{id:?}: {err}");
        }
    }

    #[tokio::test]
    async fn system_memory_matches_full_refresh() {
        // System::new() + refresh_memory() must report the same total as the old new_all()
        let reported = super::get_system_memory().await.unwrap();
        let full = sysinfo::System::new_all().total_memory();
        assert!(reported > 0);
        assert_eq!(reported, full);
    }

    const OLD_INSTANCE_JSON: &str = r#"{
        "id": "pack", "name": "Pack", "version": "1.0.0", "installedAt": "2026-01-01T00:00:00Z",
        "modloader": "forge", "modloaderVersion": "47.2.0", "minecraftVersion": "1.20.1",
        "ramAllocation": "custom", "customRam": 6144,
        "allowCustomMods": true, "allowCustomResourcepacks": true, "customProtectedPaths": null
    }"#;

    #[test]
    fn old_instance_metadata_reads_and_saves_without_new_fields() {
        let metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(metadata.jvm_profile, None);
        let saved = serde_json::to_string(&metadata).unwrap();
        assert!(!saved.contains("jvmProfile"), "{}", saved);
        // A modpack without tiers must keep producing the same instance.json
        assert_eq!(metadata.tier, None);
        assert!(!saved.contains("tier"), "{}", saved);
    }

    #[test]
    fn instance_tier_round_trips() {
        let mut metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        metadata.tier = Some("low".into());
        let saved = serde_json::to_value(&metadata).unwrap();
        assert_eq!(saved["tier"], "low");
        let back: super::InstanceMetadata = serde_json::from_value(saved).unwrap();
        assert_eq!(back.tier.as_deref(), Some("low"));
    }

    #[test]
    fn instance_jvm_profile_round_trips_as_camel_case() {
        let mut metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        metadata.jvm_profile = Some("balanced".into());
        let saved = serde_json::to_value(&metadata).unwrap();
        assert_eq!(saved["jvmProfile"], "balanced");
        let back: super::InstanceMetadata = serde_json::from_value(saved).unwrap();
        assert_eq!(back.jvm_profile.as_deref(), Some("balanced"));
    }

    #[test]
    fn an_old_instance_json_without_tier_parked_round_trips_without_writing_it() {
        let old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(old.tier_parked, None);
        let saved = serde_json::to_string(&old).unwrap();
        assert!(!saved.contains("tierParked"));
        let mut with_marker = old;
        with_marker.tier_parked = Some(vec!["mods/a.jar".into()]);
        let back: super::InstanceMetadata = serde_json::from_str(&serde_json::to_string(&with_marker).unwrap()).unwrap();
        assert_eq!(back.tier_parked, Some(vec!["mods/a.jar".to_string()]));
    }

    #[test]
    fn regenerated_metadata_keeps_the_java_profile() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.jvm_profile = Some("high".into());
        let mut new = crate::filesystem::create_instance_metadata(
            "pack".into(), "Pack".into(), "1.1.0".into(), "forge".into(), "47.3.0".into(), "1.20.1".into(),
        );
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.jvm_profile.as_deref(), Some("high"));
        // The old instance had "custom" 6144 MB: kept after update/repair
        assert_eq!(new.ram_allocation.as_deref(), Some("custom"));
        assert_eq!(new.custom_ram, Some(6144));
    }

    fn regenerated(recommended: Option<u32>) -> super::InstanceMetadata {
        let mut new = crate::filesystem::create_instance_metadata(
            "pack".into(), "Pack".into(), "1.1.0".into(), "forge".into(), "47.3.0".into(), "1.20.1".into(),
        );
        // Same default the installer writes (launcher.rs)
        new.recommended_ram = recommended;
        new.ram_allocation = Some(if recommended.is_some() { "recommended" } else { "global" }.to_string());
        new
    }

    #[test]
    fn regenerated_metadata_keeps_global_ram() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.ram_allocation = Some("global".into());
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("global"));
        // The custom value is remembered for the slider even when not in use
        assert_eq!(new.custom_ram, Some(6144));
    }

    #[test]
    fn regenerated_metadata_takes_the_new_recommended_ram() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.ram_allocation = Some("recommended".into());
        old.custom_ram = None;
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("recommended"));
        assert_eq!(new.recommended_ram, Some(8192));

        // Recommended RAM gone from the new version: the installer default (global) stays
        let mut new = regenerated(None);
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("global"));
        assert_eq!(new.custom_ram, None);
    }

    #[test]
    fn custom_ram_without_a_value_is_not_carried_over() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.custom_ram = None; // "custom" but no value: would silently mean global
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("recommended"));
    }

    #[test]
    fn user_settings_without_jvm_profile_still_parse() {
        let settings: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "P", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        })).unwrap();
        assert_eq!(settings.jvm_profile, None);
        let with: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "P", "allocatedRam": 4096, "authMethod": "offline", "jvmProfile": "low",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        })).unwrap();
        assert_eq!(with.jvm_profile.as_deref(), Some("low"));
    }

    #[tokio::test]
    async fn update_instance_jvm_settings_validates_before_touching_disk() {
        let bad_id = super::update_instance_jvm_settings("../etc".into(), Some("low".into())).await;
        assert!(bad_id.is_err());
        let bad_profile = super::update_instance_jvm_settings("lk-test-no-such-pack".into(), Some("turbo".into())).await;
        assert_eq!(bad_profile, Err("INVALID_PROFILE".to_string()));
    }

    #[tokio::test]
    async fn update_instance_java_settings_validates_before_touching_disk() {
        let bad_id = super::update_instance_java_settings("../etc".into(), Some("temurin".into())).await;
        assert!(bad_id.is_err());
        let bad_value = super::update_instance_java_settings("lk-test-no-such-pack".into(), Some("graalvm".into())).await;
        assert_eq!(bad_value, Err("INVALID_JAVA_DISTRIBUTION".to_string()));
    }

    #[test]
    fn the_server_category_wins_over_instance_json() {
        use super::effective_category;
        assert_eq!(effective_category(Some("official"), Some("community")).as_deref(), Some("official"));
        assert_eq!(effective_category(None, Some("partner")).as_deref(), Some("partner"));
        // Unknown server values are ignored
        assert_eq!(effective_category(Some("weird"), Some("official")).as_deref(), Some("official"));
        assert_eq!(effective_category(None, None), None);
    }

    #[tokio::test]
    async fn world_backup_commands_validate_before_touching_disk() {
        assert!(super::list_world_backups("../etc".into()).await.is_err());
        assert!(super::restore_world_backup("../etc".into(), "2026-01-01_00-00-00.zip".into()).await.is_err());
        let bad_name = super::restore_world_backup("lk-test-no-such-pack".into(), "../../x.zip".into()).await;
        assert_eq!(bad_name, Err("WORLD_BACKUP_INVALID_NAME".to_string()));
    }

    #[test]
    fn world_backup_setting_is_optional_and_on_by_default() {
        let settings: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "Steve", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        }))
        .unwrap();
        assert_eq!(settings.backup_worlds_before_update, None);
        assert_ne!(settings.backup_worlds_before_update, Some(false), "missing must mean on");
        let off: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "Steve", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null,
            "backupWorldsBeforeUpdate": false
        }))
        .unwrap();
        assert_eq!(off.backup_worlds_before_update, Some(false));
    }

    #[test]
    fn instance_java_distribution_round_trips_and_is_optional() {
        let old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(old.java_distribution, None);
        // Not written when unset, so older launchers read the same file
        assert!(serde_json::to_value(&old).unwrap().get("javaDistribution").is_none());

        let mut with = old.clone();
        with.java_distribution = Some("temurin".into());
        let json = serde_json::to_value(&with).unwrap();
        assert_eq!(json["javaDistribution"], "temurin");
        let back: super::InstanceMetadata = serde_json::from_value(json).unwrap();
        assert_eq!(back.java_distribution.as_deref(), Some("temurin"));
    }

    #[test]
    fn regenerated_metadata_keeps_the_java_distribution() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.java_distribution = Some("temurin".into());
        let mut new = regenerated(None);
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.java_distribution.as_deref(), Some("temurin"));
    }
}
