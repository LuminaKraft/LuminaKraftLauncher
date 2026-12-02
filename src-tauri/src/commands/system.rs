//! Launcher/system information, URLs, data location and meta storage.

use crate::*;

#[tauri::command]
pub(crate) async fn get_launcher_version() -> Result<String, String> {
    Ok(env!("CARGO_PKG_VERSION").to_string())
}

#[tauri::command]
pub(crate) async fn get_platform() -> Result<String, String> {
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
pub(crate) async fn get_system_memory() -> Result<u64, String> {
    Ok(total_memory_bytes())
}

/// Total RAM in bytes. Only memory is refreshed: new_all() would also enumerate every process.
pub(crate) fn total_memory_bytes() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.total_memory()
}

#[tauri::command]
pub(crate) async fn get_supported_loaders() -> Result<Vec<String>, String> {
    Ok(minecraft::get_supported_loaders().iter().map(|s| s.to_string()).collect())
}

#[tauri::command]
pub(crate) async fn validate_modpack_config(modpack: Modpack) -> Result<bool, String> {
    match launcher::validate_modpack(&modpack) {
        Ok(_) => Ok(true),
        Err(_) => Ok(false), // Return false instead of error for validation check
    }
}

#[tauri::command]
pub(crate) async fn check_instance_needs_update(modpack: Modpack) -> Result<bool, String> {
    match filesystem::get_instance_metadata(&modpack.id).await {
        Ok(Some(metadata)) => {
            Ok(minecraft::check_instance_needs_update(&modpack, &metadata).await)
        }
        Ok(None) => Ok(true), // No instance exists, needs "update" (install)
        Err(e) => Err(format!("Failed to check instance metadata: {}", e)),
    }
}

/// Open the folder with launcher.log / launcher.old.log so players can send them to support
#[tauri::command]
pub(crate) async fn open_logs_folder(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = log_file::logs_dir().ok_or("Could not find the logs folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("Failed to open logs folder: {}", e))
}

#[tauri::command]
pub(crate) async fn open_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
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
pub(crate) async fn get_data_location() -> Result<paths::DataLocation, String> {
    paths::describe().map_err(|e| e.to_string())
}

/// Change the data folder (None = back to the default). Copies the current data
/// first; the frontend restarts the launcher right after. Refused while playing,
/// launching, installing, downloading Java or restoring a world backup, and nothing of
/// that can start until the restart.
#[tauri::command]
pub(crate) async fn set_data_location(path: Option<String>) -> Result<u64, String> {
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
pub(crate) async fn get_launcher_data_dir_path() -> Result<String, String> {
    paths::launcher_root()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

pub(crate) fn is_safe_external_url(url: &str) -> bool {
    let lower = url.trim().to_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

#[tauri::command]
pub(crate) async fn focus_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.set_focus()
            .map_err(|e| format!("Failed to focus window: {}", e))?;
        window.show()
            .map_err(|e| format!("Failed to show window: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn get_meta_storage_info() -> Result<String, String> {
    match launcher::get_meta_storage_info().await {
        Ok(info) => Ok(serde_json::to_string(&info).unwrap()),
        Err(e) => Err(format!("Failed to get meta storage info: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn cleanup_meta_storage() -> Result<Vec<String>, String> {
    match launcher::cleanup_meta_storage().await {
        Ok(items) => Ok(items),
        Err(e) => Err(format!("Failed to cleanup meta storage: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn list_minecraft_versions() -> Result<Vec<String>, String> {
    launcher::list_minecraft_versions()
        .await
        .map_err(|e| e.to_string())
}
