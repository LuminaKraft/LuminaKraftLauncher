use anyhow::{Result, anyhow, Context};
use std::path::Path;
use std::fs;
use super::types::CurseForgeManifest;



/// Read manifest from extracted directory
pub fn read_manifest(temp_dir: &Path) -> Result<CurseForgeManifest> {
    let manifest_path = temp_dir.join("manifest.json");
    if !manifest_path.exists() {
        return Err(anyhow!("INVALID_MODPACK: manifest.json not found in the modpack"));
    }

    let manifest_content = fs::read_to_string(&manifest_path)
        .context("Could not read manifest.json")?;

    let manifest: CurseForgeManifest = serde_json::from_str(&manifest_content)
        .context("INVALID_MODPACK: could not parse manifest.json")?;

    // The overrides folder must be a folder inside the ZIP, never "../.." or "C:\Users"
    if !crate::modpack::is_safe_relative_path(&manifest.overrides) {
        return Err(anyhow!("INVALID_MODPACK: unsafe overrides folder in manifest.json: {}", manifest.overrides));
    }

    Ok(manifest)
}

/// Extract modloader information from manifest
pub fn get_modloader_info(manifest: &CurseForgeManifest) -> Result<(String, String)> {
    // Buscar el modloader primario
    for loader in &manifest.minecraft.mod_loaders {
        if loader.primary {
            return parse_loader_id(&loader.id);
        }
    }

    // Si no se encuentra un modloader primario, usar el primer modloader disponible
    if let Some(loader) = manifest.minecraft.mod_loaders.first() {
        return parse_loader_id(&loader.id);
    }

    Err(anyhow!("INVALID_MODPACK: no modloader information in the manifest"))
}

fn parse_loader_id(loader_id: &str) -> Result<(String, String)> {
    // El formato típico es "forge-40.2.0" o "forge-47.4.0"
    let parts: Vec<&str> = loader_id.split('-').collect();
    if parts.len() >= 2 {
        let modloader_name = parts[0].to_lowercase();
        let modloader_version = parts[1].to_string();
        Ok((modloader_name, modloader_version))
    } else {
        Err(anyhow!("Invalid loader ID format: {}", loader_id))
    }
}

/// Process overrides from the manifest
pub fn process_overrides<F>(
    manifest: &CurseForgeManifest, 
    temp_dir: &Path, 
    stage: &mut crate::utils::install_stage::InstallStage,
    emit_progress: F
) -> Result<std::collections::HashSet<String>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static,
{
    crate::utils::install_stage::relative(Path::new(&manifest.overrides))?;
    let mut inventory = std::collections::HashSet::new();
    let overrides_dir = temp_dir.join(&manifest.overrides);

    if overrides_dir.exists() && overrides_dir.is_dir() {
        emit_progress(
            "progress.processingAdditionalFiles".to_string(),
            97.0,
            "processing_overrides".to_string()
        );

        inventory.extend(stage.stage_overrides(&overrides_dir)?);

        emit_progress(
            "progress.additionalFilesCompleted".to_string(),
            99.0,
            "overrides_completed".to_string()
        );
    } else {
        emit_progress(
            "progress.noModpackFiles".to_string(),
            99.0,
            "no_overrides_found".to_string()
        );
    }

    Ok(inventory)
}

/// Get relative paths from the overrides folder recursively
/// NOTE: Always uses forward slashes for cross-platform consistency
pub fn get_override_relative_paths(manifest: &CurseForgeManifest, temp_dir: &Path) -> std::collections::HashSet<String> {
    use walkdir::WalkDir;
    let mut paths = std::collections::HashSet::new();
    // The same folder process_overrides copies from (usually "overrides")
    let overrides_dir = temp_dir.join(&manifest.overrides);

    if !overrides_dir.exists() || !overrides_dir.is_dir() {
        return paths;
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

    if !paths.is_empty() {
        println!("📦 [CurseForge] Found {} files in overrides recursive", paths.len());
    }

    paths
} 