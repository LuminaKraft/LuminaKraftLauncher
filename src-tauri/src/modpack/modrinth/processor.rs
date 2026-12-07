use std::path::Path;
use crate::utils::install_stage::InstallStage;
use anyhow::{Result, anyhow};
use std::fs;
use std::collections::HashSet;
use super::manifest::{read_manifest, get_modloader_info, process_overrides, get_override_relative_paths, get_minecraft_version};
use super::downloader::download_files_with_failed_tracking;
use crate::modpack::extract_zip;

/// Process a Modrinth modpack (.mrpack) with progress tracking and failed file detection
/// 
pub async fn process_modrinth_modpack_with_failed_tracking<F>(
    modpack_zip_path: &Path,
    stage: &mut InstallStage,
    emit_progress: F,
    max_concurrent_downloads: Option<usize>,
) -> Result<(String, String, String, Option<u32>, Vec<serde_json::Value>, HashSet<String>)>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    emit_progress(
        "processing_modrinth".to_string(),
        0.0,
        "processing_modrinth".to_string()
    );

    let temp_dir = stage.workspace().join("extract");

    fs::create_dir_all(&temp_dir)
        .map_err(|e| anyhow!("Failed to create temp directory {}: {}", temp_dir.display(), e))?;

    emit_progress(
        "progress.extractingModpack".to_string(),
        5.0,
        "extracting_modpack".to_string()
    );

    // Extract ZIP to temp directory in a blocking task to avoid starving tokio runtime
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

    // Read Modrinth manifest
    let manifest = read_manifest(&temp_dir)?;

    // Get Minecraft version from manifest
    let minecraft_version = get_minecraft_version(&manifest)?;

    emit_progress(
        format!("Modpack: {} v{} (Minecraft {})", manifest.name, manifest.version_id, minecraft_version),
        15.0,
        "modpack_info".to_string()
    );

    for name in ["overrides", "client-overrides"] {
        for folder in crate::modpack::layout::matching_folders(&temp_dir, name) {
            crate::modpack::layout::canonicalize_top_folders(&folder)?;
        }
    }

    // Get override relative paths BEFORE downloading files
    let override_paths = get_override_relative_paths(&temp_dir);

    if !override_paths.is_empty() {
        println!("📦 [Modrinth] Found {} files in overrides", override_paths.len());
    }

    // Download files from Modrinth CDN
    emit_progress(
        "".to_string(),
        20.0,
        "preparing_downloads".to_string()
    );

    let mut download_manifest = manifest.clone();
    download_manifest.files.clear();
    for file in manifest.files.iter().filter(|file| file.is_client_supported()) {
        let reuse = !file.hashes.sha1.is_empty() && !override_paths.contains(&file.path)
            && stage.source_sha1(Path::new(&file.path))?.is_some_and(|sha1| sha1.eq_ignore_ascii_case(&file.hashes.sha1));
        if !reuse {
            download_manifest.files.push(file.clone());
        }
    }
    let bytes = download_manifest.files.iter()
        .filter(|file| !override_paths.contains(&file.path))
        .fold(0u64, |total, file| total.saturating_add(file.file_size));
    crate::launcher::check_operation_space(stage.workspace(), bytes)?;

    let (failed_files, _expected_filenames) = download_files_with_failed_tracking(
        &download_manifest,
        &stage.tree,
        emit_progress.clone(),
        20.0,
        90.0,
        &override_paths,
        max_concurrent_downloads,
    ).await?;

    // ===== UPDATE FLOW CLEANUP =====
    // Build complete list of expected files from manifest
    let mut all_new_expected: HashSet<String> = HashSet::new();

    // Add files from manifest (paths like "mods/sodium.jar")
    for file in manifest.files.iter().filter(|file| file.is_client_supported()) {
        all_new_expected.insert(file.path.clone());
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

    all_new_expected.extend(process_overrides(&temp_dir, stage, emit_progress.clone())?);

    if stage.is_update() {
        for file in manifest.files.iter().filter(|file| file.is_client_required()) {
            anyhow::ensure!(
                !failed_files.iter().any(|failed| failed.get("path").and_then(serde_json::Value::as_str) == Some(&file.path)),
                "INSTANCE_REQUIRED_FILE_MISSING: {}", file.path
            );
            let sha1 = (!override_paths.contains(&file.path) && !file.hashes.sha1.is_empty())
                .then(|| file.hashes.sha1.clone());
            stage.require(Path::new(&file.path).to_owned(), sha1)?;
        }
    }
    // A required one has already stopped the update above
    stage.hold_removals(
        manifest.files.iter()
            .filter(|file| file.is_client_supported() && !file.is_client_required())
            .filter(|file| failed_files.iter().any(|failed| failed["path"].as_str() == Some(&file.path)))
            .map(|file| file.path.clone())
            .collect(),
    );
    for path in failed_files.iter().filter_map(|entry| entry["path"].as_str()) {
        all_new_expected.remove(path);
        stage.keep_unmanaged(Path::new(path).to_owned());
    }

    // Get modloader info
    let (modloader, modloader_version) = get_modloader_info(&manifest)?;

    // Modrinth doesn't have recommendedRam in the manifest format
    // We could potentially parse it from pack metadata in the future
    let recommended_ram: Option<u32> = None;

    emit_progress(
        "modrinth_completed".to_string(),
        100.0,
        "modrinth_completed".to_string()
    );

    Ok((modloader, modloader_version, minecraft_version, recommended_ram, failed_files, all_new_expected))
}

pub(crate) fn cleanup_old_vs_new(
    old_installed_files: &HashSet<String>,
    new_expected_files: &HashSet<String>,
    instance_dir: &Path
) -> usize {
    let mut removed = 0;

    for old_file in old_installed_files {
        if new_expected_files.contains(old_file) {
            continue;
        }

        // The list is read back from instance.json: never delete outside the instance
        if !crate::modpack::is_safe_relative_path(old_file) {
            println!("⚠️ [Modrinth][Update] Ignoring unsafe path in the previous file list: {}", old_file);
            continue;
        }

        let file_path = instance_dir.join(old_file);
        if file_path.exists()
            && fs::remove_file(&file_path).is_ok() {
                println!("🗑️ [Modrinth][Update] Removed: {}", old_file);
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
