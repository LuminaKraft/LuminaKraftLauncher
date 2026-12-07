use crate::utils::install_stage::InstallStage;
use anyhow::{Result, anyhow};
use std::path::Path;
use std::fs;
use std::collections::HashSet;
use super::manifest::{read_manifest, get_modloader_info, process_overrides, get_override_relative_paths};
use super::downloader::download_mods_with_filenames;
use crate::modpack::extract_zip;

/// Process a CurseForge modpack with progress tracking and failed mod detection
pub async fn process_curseforge_modpack_with_failed_tracking<F>(
    modpack_zip_path: &Path,
    stage: &mut InstallStage,
    emit_progress: F,
    auth_token: Option<&str>,
    anon_key: &str,
    max_concurrent_downloads: Option<usize>,
) -> Result<(String, String, Option<u32>, Vec<serde_json::Value>, HashSet<String>)>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    emit_progress(
        "processing_curseforge".to_string(),
        0.0,
        "processing_curseforge".to_string()
    );

    let instance_dir = stage.tree.clone();
    let temp_dir = stage.workspace().join("extract");

    fs::create_dir_all(&temp_dir)
        .map_err(|e| anyhow!("Failed to create temp directory {}: {}", temp_dir.display(), e))?;

    emit_progress(
        "progress.extractingModpack".to_string(),
        5.0,
        "extracting_modpack".to_string()
    );

    // Extract ZIP to temp directory in a blocking task (rayon parallelism + sync I/O would
    // starve the tokio runtime otherwise).
    {
        let zip_path = modpack_zip_path.to_path_buf();
        let dest = temp_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip(&zip_path, &dest)).await??;
    }

    emit_progress(
        "progress.readingManifest".to_string(),
        10.0,
        "reading_manifest".to_string()
    );

    // Read manifest
    let manifest = read_manifest(&temp_dir)?;

    emit_progress(
        format!("Modpack: {} v{} (Minecraft {})", manifest.name, manifest.version, manifest.minecraft.version),
        15.0,
        "modpack_info".to_string()
    );

    for folder in crate::modpack::layout::matching_folders(&temp_dir, &manifest.overrides) {
        crate::modpack::layout::canonicalize_top_folders(&folder)?;
    }

    // Get override filenames BEFORE downloading mods
    let override_paths = get_override_relative_paths(&manifest, &temp_dir);

    if !override_paths.is_empty() {
        println!("📦 Found {} files in overrides that will be available during download check", override_paths.len());
    }

    // Download mods - this also returns the expected filenames for cleanup
    emit_progress(
        "".to_string(),
        20.0,
        "preparing_mod_downloads".to_string()
    );

    let (failed_mods, expected_names, resolved) = download_mods_with_filenames(&manifest, stage, emit_progress.clone(), 20.0, 90.0, auth_token, anon_key, &override_paths, max_concurrent_downloads).await?;

    let mut all_new_expected: HashSet<String> = HashSet::new();

    // Add mods from expected_filenames (from CurseForge API)
    for filename in &expected_names {
        if filename.to_lowercase().ends_with(".zip") {
            // Shader packs were moved to shaderpacks/ by the downloader
            if instance_dir.join("shaderpacks").join(filename).is_file()
                || (!instance_dir.join("resourcepacks").join(filename).is_file()
                    && stage.installed_file(&Path::new("shaderpacks").join(filename))?.is_some())
            {
                all_new_expected.insert(format!("shaderpacks/{}", filename));
            } else {
                all_new_expected.insert(format!("resourcepacks/{}", filename));
            }
        } else {
            all_new_expected.insert(format!("mods/{}", filename));
        }
    }

    // Add files from overrides
    for path in &override_paths {
        all_new_expected.insert(path.clone());
    }

    emit_progress(
        "processing_overrides".to_string(),
        95.0,
        "processing_overrides".to_string()
    );

    all_new_expected.extend(process_overrides(&manifest, &temp_dir, stage, emit_progress.clone())?);

    // Optional references still in the manifest that could not be obtained: an update must not
    // take that for the author having retired them. Manual downloads (no "error") are expected.
    stage.hold_removals(
        manifest.files.iter()
            .filter(|file| !file.required)
            .filter(|file| {
                !resolved.contains(&file.file_id)
                    || failed_mods.iter().any(|failure| {
                        failure["fileId"].as_i64() == Some(file.file_id) && failure.get("error").is_some()
                    })
            })
            .map(|file| format!("fileID {}", file.file_id))
            .collect(),
    );

    for failure in &failed_mods {
        if stage.is_update() {
            let file_id = failure["fileId"].as_i64();
            anyhow::ensure!(!manifest.files.iter().any(|file| file.required && Some(file.file_id) == file_id),
                "INSTANCE_REQUIRED_FILE_MISSING: {}", failure);
        }
        if let Some(filename) = failure["fileName"].as_str().filter(|name| crate::modpack::is_plain_file_name(name)) {
            for directory in ["mods", "resourcepacks", "shaderpacks"] {
                let path = Path::new(directory).join(filename);
                all_new_expected.remove(&path.to_string_lossy().replace('\\', "/"));
                stage.keep_unmanaged(path);
            }
        }
    }

    // Get modloader info
    let (modloader, modloader_version) = get_modloader_info(&manifest)?;

    // Extract recommended RAM from manifest (optional field)
    let recommended_ram = manifest.minecraft.recommended_ram;

    emit_progress(
        "curseforge_completed".to_string(),
        100.0,
        "curseforge_completed".to_string()
    );

    Ok((modloader, modloader_version, recommended_ram, failed_mods, all_new_expected))
}

#[cfg(test)]
fn cleanup_old_vs_new(
    old_installed_files: &HashSet<String>,
    new_expected_files: &HashSet<String>,
    instance_dir: &Path
) -> usize {
    let mut removed = 0;

    for old_file in old_installed_files {
        // Skip if file is in new manifest (still needed)
        if new_expected_files.contains(old_file) {
            continue;
        }

        // The list is read back from instance.json: never delete outside the instance
        if !crate::modpack::is_safe_relative_path(old_file) {
            println!("⚠️ [Update] Ignoring unsafe path in the previous file list: {}", old_file);
            continue;
        }

        // File was in old manifest but not in new - delete it
        let file_path = instance_dir.join(old_file);
        if file_path.exists()
            && fs::remove_file(&file_path).is_ok() {
                println!("🗑️ [Update] Removed: {}", old_file);
                removed += 1;
            }
    }

    removed
}
#[cfg(test)]
mod cleanup_path_tests {
    use super::cleanup_old_vs_new;
    use std::collections::HashSet;

    #[test]
    fn a_tampered_file_list_cannot_delete_outside_the_instance() {
        let tag = module_path!().replace("::", "-");
        let root = std::env::temp_dir().join(format!("lk-cleanup-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let instance = root.join("instance");
        std::fs::create_dir_all(instance.join("mods")).unwrap();
        std::fs::write(instance.join("mods/old.jar"), b"o").unwrap();
        std::fs::write(root.join("outside.txt"), b"x").unwrap();
        let old: HashSet<String> = ["mods/old.jar", "../outside.txt"].iter().map(|s| s.to_string()).collect();

        assert_eq!(cleanup_old_vs_new(&old, &HashSet::new(), &instance), 1);

        assert!(root.join("outside.txt").exists());
        assert!(!instance.join("mods/old.jar").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
