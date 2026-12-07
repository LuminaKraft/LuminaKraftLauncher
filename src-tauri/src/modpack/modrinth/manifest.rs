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
    
    let mut manifest: ModrinthManifest = serde_json::from_str(&manifest_content)
        .context("INVALID_MODPACK: could not parse modrinth.index.json")?;
    
    // Validate that this is a Minecraft modpack
    if manifest.game != "minecraft" {
        return Err(anyhow!("INVALID_MODPACK: this modpack is not for Minecraft (game: {})", manifest.game));
    }

    // Every file must stay inside the instance folder, and none may be the instance record
    if let Some(bad) = manifest.files.iter().find(|f| {
        !crate::modpack::is_safe_relative_path(&f.path) || crate::modpack::is_instance_metadata_name(&f.path)
    }) {
        return Err(anyhow!("INVALID_MODPACK: unsafe file path in modrinth.index.json: {}", bad.path));
    }

    let mut paths = std::collections::HashSet::new();
    for file in &mut manifest.files {
        file.path = crate::modpack::layout::canonical_top(&file.path);
        if !paths.insert(file.path.to_lowercase()) {
            return Err(anyhow!("INVALID_MODPACK: modrinth.index.json lists {} twice", file.path));
        }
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
    stage: &mut crate::utils::install_stage::InstallStage,
    emit_progress: F
) -> Result<std::collections::HashSet<String>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static,
{
    // Process main overrides folder
    let mut inventory = std::collections::HashSet::new();
    for overrides_dir in crate::modpack::layout::matching_folders(temp_dir, "overrides") {
        emit_progress(
            "progress.processingAdditionalFiles".to_string(),
            97.0,
            "processing_overrides".to_string()
        );
        
        inventory.extend(stage.stage_overrides(&overrides_dir)?);
    }
    
    // Process client-overrides folder (client-side only files)
    for client_overrides_dir in crate::modpack::layout::matching_folders(temp_dir, "client-overrides") {
        emit_progress(
            "progress.processingClientOverrides".to_string(),
            98.0,
            "processing_client_overrides".to_string()
        );
        
        inventory.extend(stage.stage_overrides(&client_overrides_dir)?);
    }
    
    emit_progress(
        "progress.additionalFilesCompleted".to_string(),
        99.0,
        "overrides_completed".to_string()
    );
    
    Ok(inventory)
}

/// Get relative paths from overrides/ and client-overrides/ recursively
/// NOTE: Always uses forward slashes for cross-platform consistency
pub fn get_override_relative_paths(temp_dir: &Path) -> std::collections::HashSet<String> {
    use walkdir::WalkDir;
    let mut paths = std::collections::HashSet::new();
    
    // Check both overrides and client-overrides
    let folders = ["overrides", "client-overrides"]
        .iter()
        .flat_map(|folder| crate::modpack::layout::matching_folders(temp_dir, folder));
    for overrides_dir in folders {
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

#[cfg(test)]
mod reserved_path_tests {
    use super::read_manifest;

    #[test]
    fn a_pack_cannot_download_over_the_instance_record() {
        let dir = std::env::temp_dir().join(format!("lk-mr-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = serde_json::json!({
            "formatVersion": 1, "game": "minecraft", "versionId": "1", "name": "t",
            "dependencies": { "minecraft": "1.20.1" },
            "files": [{ "path": "Instance.json", "hashes": { "sha1": "a", "sha512": "b" }, "downloads": [], "fileSize": 1 }]
        });
        std::fs::write(dir.join("modrinth.index.json"), manifest.to_string()).unwrap();
        let error = read_manifest(&dir).unwrap_err().to_string();
        assert!(error.starts_with("INVALID_MODPACK"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
