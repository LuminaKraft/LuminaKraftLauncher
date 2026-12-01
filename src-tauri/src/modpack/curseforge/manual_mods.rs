//! Mods the player adds by hand after CurseForge refused to serve them for automatic download.
//!
//! A hand-added jar must be byte-identical to the official CurseForge file for a mod that
//! actually failed during this instance's install. Only then is it registered in the signed
//! integrity data, so protected modpacks (allow_custom_mods = false) still launch while a
//! player cannot slip in an arbitrary jar through this path.

use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::downloader::{fetch_mod_files_batch, verify_file_hash};
use crate::filesystem;
use crate::modpack::integrity;

const PENDING_FILE: &str = "pending_manual_mods.json";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualModUpload {
    pub path: String,
    pub file_id: i64,
}

/// Save the CurseForge file IDs that failed during install (removes the list when none failed)
pub fn save_pending(instance_dir: &Path, failed_mods: &[serde_json::Value]) -> Result<()> {
    let path = instance_dir.join(PENDING_FILE);
    let ids: Vec<i64> = failed_mods
        .iter()
        .filter_map(|m| m.get("fileId").and_then(|v| v.as_i64()))
        .collect();
    if ids.is_empty() {
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    std::fs::write(&path, serde_json::to_string(&ids)?)?;
    Ok(())
}

fn load_pending(instance_dir: &Path) -> HashSet<i64> {
    std::fs::read_to_string(instance_dir.join(PENDING_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<i64>>(&s).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

/// A CurseForge file name we can safely join onto mods/ (no separators or `..`)
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
}

/// Verify uploaded jars against CurseForge and install the ones that match.
/// Instance folder for a CurseForge file, the same rule as the downloader
fn target_folder(file_name: &str, file: &std::path::Path) -> &'static str {
    if !file_name.to_lowercase().ends_with(".zip") {
        "mods"
    } else if super::downloader::is_shader_pack(file) {
        "shaderpacks"
    } else {
        "resourcepacks"
    }
}

/// Returns how many were installed; errors if any upload was rejected.
pub async fn add_verified_mods(
    modpack_id: &str,
    uploads: Vec<ManualModUpload>,
    auth_token: Option<&str>,
    anon_key: &str,
) -> Result<usize> {
    if uploads.is_empty() {
        return Ok(0);
    }

    let instance_dir = filesystem::get_instance_dir(modpack_id)?;
    if !instance_dir.exists() {
        return Err(anyhow!("Instance not found: {}", modpack_id));
    }

    let mut pending = load_pending(&instance_dir);
    let mut rejected: Vec<String> = Vec::new();

    let wanted: Vec<&ManualModUpload> = uploads
        .iter()
        .filter(|u| {
            let ok = pending.contains(&u.file_id);
            if !ok {
                rejected.push(format!("{}::not_pending", display_name(&u.path)));
            }
            ok
        })
        .collect();

    let ids: Vec<i64> = wanted.iter().map(|u| u.file_id).collect();
    let infos = if ids.is_empty() {
        Vec::new()
    } else {
        fetch_mod_files_batch(&ids, auth_token, anon_key, |_, _| {}).await?
    };

    let mut installed: Vec<String> = Vec::new();

    for upload in wanted {
        let src = PathBuf::from(&upload.path);
        let Some(info) = infos.iter().find(|i| i.id == upload.file_id) else {
            rejected.push(format!("{}::no_data", display_name(&upload.path)));
            continue;
        };
        let Some(name) = info.file_name.as_deref().filter(|n| is_plain_file_name(n)) else {
            rejected.push(format!("{}::bad_name", display_name(&upload.path)));
            continue;
        };
        if !verify_file_hash(&src, &info.hashes) {
            rejected.push(format!("{}::hash_mismatch", display_name(&upload.path)));
            continue;
        }

        // Install under the official name so integrity paths match the manifest, in the
        // same folder the automatic download uses: .zip files are resourcepacks, or
        // shaderpacks when they hold a shaders/ folder
        let folder = target_folder(name, &src);
        let dir = instance_dir.join(folder);
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(&src, dir.join(name))
            .map_err(|e| anyhow!("Could not copy {}: {}", name, e))?;
        installed.push(format!("{}/{}", folder, name));
        pending.remove(&upload.file_id);
    }

    if !installed.is_empty() {
        register_in_integrity(modpack_id, &instance_dir, &installed).await?;
        let remaining: Vec<serde_json::Value> = pending
            .iter()
            .map(|id| serde_json::json!({ "fileId": id }))
            .collect();
        save_pending(&instance_dir, &remaining)?;
    }

    if !rejected.is_empty() {
        return Err(anyhow!(
            "MANUAL_MODS_REJECTED: {}",
            rejected.join("; ")
        ));
    }

    Ok(installed.len())
}

/// Add the new files to the signed hash list, refusing to re-sign data that was already tampered with
async fn register_in_integrity(modpack_id: &str, instance_dir: &Path, rel_paths: &[String]) -> Result<()> {
    let Some(mut metadata) = filesystem::get_instance_metadata(modpack_id).await? else {
        return Ok(());
    };
    let Some(data) = metadata.integrity.as_mut() else {
        return Ok(()); // unprotected instance: nothing to register
    };
    if !integrity::verify_signature(&data.file_hashes, &data.signature) {
        return Err(anyhow!("Instance integrity data is invalid; repair the modpack"));
    }
    // Only what the launch check verifies: a shader pack in the list would show up as a
    // "missing file" and block the game
    for rel in rel_paths.iter().filter(|r| r.starts_with("mods/") || r.starts_with("resourcepacks/")) {
        let hash = integrity::hash_file(&instance_dir.join(rel))?;
        data.file_hashes.insert(rel.clone(), hash);
    }
    data.signature = integrity::sign_hashes(&data.file_hashes)?;
    filesystem::save_instance_metadata(&metadata).await
}

fn display_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_go_to_the_same_folder_as_downloads() {
        let dir = std::env::temp_dir().join(format!("lk-manual-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shader = dir.join("shader.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&shader).unwrap());
        zip.add_directory("shaders/", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        let pack = dir.join("pack.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        zip.add_directory("assets/", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();

        assert_eq!(target_folder("jei.jar", &dir.join("jei.jar")), "mods");
        assert_eq!(target_folder("Jei.JAR", &dir.join("Jei.JAR")), "mods");
        assert_eq!(target_folder("pack.zip", &pack), "resourcepacks");
        assert_eq!(target_folder("shader.ZIP", &shader), "shaderpacks");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_file_names_reject_path_tricks() {
        assert!(is_plain_file_name("jei-1.20.1-15.2.0.jar"));
        assert!(!is_plain_file_name("../evil.jar"));
        assert!(!is_plain_file_name("sub/evil.jar"));
        assert!(!is_plain_file_name("C:evil.jar"));
        assert!(!is_plain_file_name(".."));
        assert!(!is_plain_file_name(""));
    }

    #[test]
    fn pending_list_round_trips_and_clears() {
        let dir = std::env::temp_dir().join(format!("lk-manual-mods-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let failed = vec![
            serde_json::json!({ "projectId": 1, "fileId": 111, "fileName": "a.jar" }),
            serde_json::json!({ "projectId": 2, "fileId": 222 }),
            serde_json::json!({ "fileName": "modrinth-only.jar" }),
        ];
        save_pending(&dir, &failed).unwrap();
        assert_eq!(load_pending(&dir), HashSet::from([111, 222]));

        save_pending(&dir, &[]).unwrap();
        assert!(load_pending(&dir).is_empty());
        assert!(!dir.join(PENDING_FILE).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
