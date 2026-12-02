//! Managed Java runtime commands.

use crate::*;

/// `<data>/meta/java_temurin`, without creating anything
pub(crate) fn temurin_root() -> Result<std::path::PathBuf, String> {
    Ok(paths::launcher_root()
        .map_err(|e| e.to_string())?
        .join(meta::META_FOLDER_NAME)
        .join(meta::TEMURIN_FOLDER_NAME))
}

#[tauri::command]
pub(crate) async fn get_java_runtime_info() -> Result<java_runtime::JavaRuntimeInfo, String> {
    let root = temurin_root()?;
    let installed = tokio::task::spawn_blocking(move || java_runtime::installed_runtimes(&root))
        .await
        .map_err(|e| e.to_string())?;
    Ok(java_runtime::JavaRuntimeInfo { installed, downloading: java_runtime::downloading() })
}

/// Deletes the downloaded Temurin runtimes; returns the bytes freed.
/// "BUSY" while a game runs, a launch is starting or a Java download is in progress.
#[tauri::command]
pub(crate) async fn remove_java_runtimes() -> Result<u64, String> {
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
