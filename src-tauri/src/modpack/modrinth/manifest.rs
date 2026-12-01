use anyhow::{Result, anyhow, Context};
use std::path::Path;
use std::fs;
use super::types::{
    ModrinthManifest, 
    DEPENDENCY_MINECRAFT, 
    DEPENDENCY_FORGE, 
    DEPENDENCY_NEOFORGE, 
    DEPENDENCY_FABRIC_LOADER, 
    DEPENDENCY_QUILT_LOADER
};

/// Read manifest from extracted Modrinth modpack directory
pub fn read_manifest(temp_dir: &Path) -> Result<ModrinthManifest> {
    let manifest_path = temp_dir.join("modrinth.index.json");
    if !manifest_path.exists() {
        return Err(anyhow!("INVALID_MODPACK: modrinth.index.json not found in the modpack"));
    }
    
    let manifest_content = fs::read_to_string(&manifest_path)
        .context("Could not read modrinth.index.json")?;
    
    let manifest: ModrinthManifest = serde_json::from_str(&manifest_content)
        .context("INVALID_MODPACK: could not parse modrinth.index.json")?;
    
    // Validate that this is a Minecraft modpack
    if manifest.game != "minecraft" {
        return Err(anyhow!("INVALID_MODPACK: this modpack is not for Minecraft (game: {})", manifest.game));
    }

    // Every file must stay inside the instance folder
    if let Some(bad) = manifest.files.iter().find(|f| !crate::modpack::is_safe_relative_path(&f.path)) {
        return Err(anyhow!("INVALID_MODPACK: unsafe file path in modrinth.index.json: {}", bad.path));
    }
    
    Ok(manifest)
}

/// Extract modloader information from manifest dependencies
/// Returns (modloader_name, modloader_version)
pub fn get_modloader_info(manifest: &ModrinthManifest) -> Result<(String, String)> {
    // Check for each modloader type in order of priority
    if let Some(version) = manifest.dependencies.get(DEPENDENCY_FORGE) {
        return Ok(("forge".to_string(), version.clone()));
    }
    
    if let Some(version) = manifest.dependencies.get(DEPENDENCY_NEOFORGE) {
        return Ok(("neoforge".to_string(), version.clone()));
    }
    
    if let Some(version) = manifest.dependencies.get(DEPENDENCY_FABRIC_LOADER) {
        return Ok(("fabric".to_string(), version.clone()));
    }
    
    if let Some(version) = manifest.dependencies.get(DEPENDENCY_QUILT_LOADER) {
        return Ok(("quilt".to_string(), version.clone()));
    }
    
    Err(anyhow!("INVALID_MODPACK: no modloader information in the Modrinth manifest"))
}

/// Get Minecraft version from manifest dependencies
pub fn get_minecraft_version(manifest: &ModrinthManifest) -> Result<String> {
    manifest.dependencies
        .get(DEPENDENCY_MINECRAFT)
        .cloned()
        .ok_or_else(|| anyhow!("INVALID_MODPACK: no Minecraft version in the manifest"))
}

/// Process overrides from the Modrinth modpack
/// Modrinth uses "overrides" and "client-overrides" folders
pub fn process_overrides<F>(
    temp_dir: &Path, 
    instance_dir: &Path,
    emit_progress: F
) -> Result<()> 
where
    F: Fn(String, f32, String) + Send + Sync + 'static,
{
    // Process main overrides folder
    let overrides_dir = temp_dir.join("overrides");
    if overrides_dir.exists() && overrides_dir.is_dir() {
        emit_progress(
            "progress.processingAdditionalFiles".to_string(),
            97.0,
            "processing_overrides".to_string()
        );
        
        copy_dir_recursively(&overrides_dir, instance_dir)?;
    }
    
    // Process client-overrides folder (client-side only files)
    let client_overrides_dir = temp_dir.join("client-overrides");
    if client_overrides_dir.exists() && client_overrides_dir.is_dir() {
        emit_progress(
            "progress.processingClientOverrides".to_string(),
            98.0,
            "processing_client_overrides".to_string()
        );
        
        copy_dir_recursively(&client_overrides_dir, instance_dir)?;
    }
    
    emit_progress(
        "progress.additionalFilesCompleted".to_string(),
        99.0,
        "overrides_completed".to_string()
    );
    
    Ok(())
}

/// Copy a directory and its contents recursively (Parallelized)
fn copy_dir_recursively(src: &Path, dst: &Path) -> Result<()> {
    use rayon::prelude::*;
    use walkdir::WalkDir;

    if !src.is_dir() {
        return Err(anyhow!("{} is not a directory", src.display()));
    }
    
    let entries: Vec<_> = WalkDir::new(src)
        .into_iter()
        .filter_map(|e| e.ok())
        .collect();

    // Collect failures instead of ignoring them: a config or mod that silently fails to copy
    // (antivirus lock, full disk, OneDrive placeholder) leaves the player with a broken install.
    let failures: Vec<String> = entries.into_par_iter().filter_map(|entry| {
        let src_path = entry.path();
        if !src_path.is_file() {
            return None;
        }
        let relative = src_path.strip_prefix(src).ok()?;
        let dst_path = dst.join(relative);
        if dst_path.exists() && crate::modpack::is_player_settings_file(relative) {
            return None; // keep the player's own settings on updates
        }
        if let Some(parent) = dst_path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return Some(format!("{}: {}", relative.display(), e));
            }
        }
        std::fs::copy(src_path, &dst_path)
            .err()
            .map(|e| format!("{}: {}", relative.display(), e))
    }).collect();

    if !failures.is_empty() {
        return Err(anyhow!(
            "Could not copy {} modpack file(s) (antivirus or full disk?): {}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
        ));
    }

    Ok(())
}

/// Get relative paths from overrides/ and client-overrides/ recursively
/// NOTE: Always uses forward slashes for cross-platform consistency
pub fn get_override_relative_paths(temp_dir: &Path) -> std::collections::HashSet<String> {
    use walkdir::WalkDir;
    let mut paths = std::collections::HashSet::new();
    
    // Check both overrides and client-overrides
    for override_folder in &["overrides", "client-overrides"] {
        let overrides_dir = temp_dir.join(override_folder);
        
        if !overrides_dir.exists() || !overrides_dir.is_dir() {
            continue;
        }
        
        for entry in WalkDir::new(&overrides_dir).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_file() {
                if let Ok(relative) = path.strip_prefix(&overrides_dir) {
                    // Normalize to forward slashes for cross-platform consistency
                    let normalized_path = relative.to_string_lossy().replace('\\', "/");
                    
                    // RESTRICTION: Only track mods/ and resourcepacks/ for integrity
                    // This avoids tracking config/, scripts/, etc. which are allowed to change
                    let is_managed_path = (normalized_path.starts_with("mods/") && normalized_path.to_lowercase().ends_with(".jar"))
                        || (normalized_path.starts_with("resourcepacks/") && normalized_path.to_lowercase().ends_with(".zip"));
                    
                    if is_managed_path {
                        paths.insert(normalized_path);
                    }
                }
            }
        }
    }
    
    if !paths.is_empty() {
        println!("📦 [Modrinth] Found {} files in overrides/client-overrides", paths.len());
    }
    
    paths
}
