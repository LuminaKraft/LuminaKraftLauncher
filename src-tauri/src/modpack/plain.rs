//! A modpack that is just a ZIP of the instance folder: no `manifest.json` nor
//! `modrinth.index.json`, so the archive itself is the list of what the pack installs.

use anyhow::{anyhow, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::modrinth::processor::cleanup_old_vs_new;
use super::{extract_zip, integrity, move_dir_contents};

#[derive(Debug)]
pub(crate) struct InstallFileConflict(String);

impl std::fmt::Display for InstallFileConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "INSTALL_FILE_CONFLICT: {}", self.0)
    }
}

impl std::error::Error for InstallFileConflict {}

/// Install a plain ZIP into the instance and return the files the pack owns, which become the
/// integrity list. Without it an official pack rejected all of its own mods at launch.
///
/// The previous hashes must come from verified installation metadata.
#[allow(clippy::too_many_arguments)]
pub async fn install_plain_zip(
    zip_path: &Path,
    instance_dir: &Path,
    category: Option<&str>,
    allow_custom_mods: bool,
    allow_custom_resourcepacks: bool,
    custom_protected_paths: Option<Vec<String>>,
    previous_hashes: HashMap<String, String>,
) -> Result<HashSet<String>> {
    let zip_path = zip_path.to_path_buf();
    let instance_dir = instance_dir.to_path_buf();
    let is_managed = matches!(category, Some("official" | "partner"));
    tokio::task::spawn_blocking(move || {
        // Keep the candidate outside the published instance until preflight accepts it.
        let parent = instance_dir.parent().ok_or_else(|| anyhow!("Instance has no parent"))?;
        std::fs::create_dir_all(parent)?;
        let temp_path = parent.join(format!("temp_extract_{}", chrono::Utc::now().timestamp_nanos_opt().ok_or_else(|| anyhow!("Time out of range"))?));
        std::fs::create_dir(&temp_path)?;
        let temp = TempDir(temp_path);
        extract_zip(&zip_path, &temp.0)?;
        super::layout::canonicalize_top_folders(&temp.0)?;

        let protected = integrity::sanitize_protected_paths(&custom_protected_paths);
        let mut expected: HashSet<String> = files_under(&temp.0, &temp.0)
            .into_iter()
            .filter(|path| is_pack_file(path, &protected))
            .collect();

        let current = integrity::calculate_instance_hashes(&instance_dir, &custom_protected_paths)?;
        let mut obsolete = HashSet::new();
        let mut preserve = Vec::new();
        let mut conflicts = Vec::new();
        for (path, actual_hash) in &current {
            let from_pack = previous_hashes.get(path).is_some_and(|old| old.eq_ignore_ascii_case(actual_hash));
            if expected.contains(path) {
                if !from_pack && !integrity::hash_file(&temp.0.join(path))?.eq_ignore_ascii_case(actual_hash) {
                    if is_managed && integrity::requires_managed_file(path, allow_custom_mods, allow_custom_resourcepacks, &protected) {
                        conflicts.push(path.clone());
                    } else {
                        preserve.push(path.clone());
                    }
                }
            } else if from_pack {
                obsolete.insert(path.clone());
            } else if is_managed && integrity::requires_managed_file(path, allow_custom_mods, allow_custom_resourcepacks, &protected) {
                conflicts.push(path.clone());
            }
        }
        if !conflicts.is_empty() {
            conflicts.sort_unstable();
            return Err(InstallFileConflict(serde_json::to_string(&conflicts)?).into());
        }

        for path in preserve {
            std::fs::remove_file(temp.0.join(&path))?;
            expected.remove(&path);
        }
        cleanup_old_vs_new(&obsolete, &expected, &instance_dir);
        move_dir_contents(&temp.0, &instance_dir)?;

        Ok(expected)
    })
    .await
    .map_err(|e| anyhow!("Install task panicked: {}", e))?
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove extraction folder {}: {error}", self.0.display());
        }
    }
}

/// Files under `dir` (or `dir` itself if it is a file) as `/`-separated paths relative to `base`
fn files_under(dir: &Path, base: &Path) -> Vec<String> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let relative = entry.path().strip_prefix(base).ok()?;
            Some(relative.to_string_lossy().replace('\\', "/"))
        })
        .collect()
}

/// Configs, saves and the like are the player's once installed: tracking them would let the
/// next update delete them
fn is_pack_file(path: &str, protected: &[String]) -> bool {
    let lower = path.to_lowercase();
    (path.starts_with("mods/") && lower.ends_with(".jar"))
        || (path.starts_with("resourcepacks/") && lower.ends_with(".zip"))
        || protected.iter().any(|p| path == p || path.starts_with(&format!("{}/", p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("lk-plain-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("instance")).unwrap();
            Fixture(root)
        }

        fn instance(&self) -> PathBuf {
            self.0.join("instance")
        }

        fn zip(&self, files: &[&str]) -> PathBuf {
            let path = self.0.join("pack.zip");
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for name in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(b"from the pack").unwrap();
            }
            zip.finish().unwrap();
            path
        }

        fn write(&self, path: &str) {
            let full = self.instance().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, b"the player's").unwrap();
        }

        fn has(&self, path: &str) -> bool {
            self.instance().join(path).exists()
        }

        async fn install(&self, files: &[&str], category: &str, allow: bool, old: HashMap<String, String>) -> HashSet<String> {
            install_plain_zip(&self.zip(files), &self.instance(), Some(category), allow, allow, None, old)
                .await
                .unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn set(paths: &[&str]) -> HashSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[tokio::test]
    async fn an_official_zip_without_manifest_passes_its_own_verification() {
        let f = Fixture::new("verify");
        let managed = f
            .install(&["mods/a.jar", "resourcepacks/r.zip", "config/c.toml", "minecraftinstance.json"], "official", false, HashMap::new())
            .await;

        assert_eq!(managed, set(&["mods/a.jar", "resourcepacks/r.zip"]));
        assert!(f.has("config/c.toml"));
        let data = integrity::create_integrity_data_from_list(&f.instance(), &managed, None).unwrap();
        assert!(integrity::verify_integrity(&f.instance(), &data, false, false, &None).is_valid);
        assert!(std::fs::read_dir(f.instance()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("temp_extract")));
    }

    #[tokio::test]
    async fn an_install_keeps_directories_without_proven_launcher_ownership() {
        let f = Fixture::new("unknown-extraction");
        f.write("temp_extract_legacy/player-file.txt");

        f.install(&["mods/a.jar"], "community", true, HashMap::new()).await;

        let path = f.instance().join("temp_extract_legacy/player-file.txt");
        assert_eq!(std::fs::read(path).unwrap(), b"the player's");
    }

    #[tokio::test]
    async fn an_update_removes_the_mods_the_pack_dropped_and_keeps_the_players() {
        let f = Fixture::new("update");
        f.install(&["mods/old.jar", "mods/kept.jar", "mods/modified.jar"], "official", true, HashMap::new()).await;
        let old = integrity::calculate_instance_hashes(&f.instance(), &None).unwrap();
        f.write("mods/modified.jar");
        f.write("mods/own.jar");
        f.write("options.txt");

        let new = f.install(&["mods/kept.jar", "mods/new.jar", "mods/own.jar", "options.txt"], "official", true, old).await;

        assert_eq!(new, set(&["mods/kept.jar", "mods/new.jar"]));
        assert!(!f.has("mods/old.jar"));
        assert_eq!(std::fs::read(f.instance().join("mods/own.jar")).unwrap(), b"the player's");
        assert_eq!(std::fs::read(f.instance().join("mods/modified.jar")).unwrap(), b"the player's");
        assert_eq!(std::fs::read(f.instance().join("options.txt")).unwrap(), b"the player's");
    }

    #[tokio::test]
    async fn an_official_restricted_pack_refuses_conflicts_without_changing_the_instance() {
        let f = Fixture::new("managed");
        let installed = f.install(&["mods/previous.jar"], "official", false, HashMap::new()).await;
        let previous = integrity::create_integrity_data_from_list(&f.instance(), &installed, None).unwrap();
        f.write("mods/extra.JAR");
        f.write("resourcepacks/extra.zip");
        f.write("saves/world/level.dat");
        f.write("options.txt");
        let paths = files_under(&f.instance(), &f.instance());
        let before: HashMap<_, _> = paths.into_iter()
            .map(|path| (path.clone(), std::fs::read(f.instance().join(path)).unwrap()))
            .collect();

        let error = install_plain_zip(
            &f.zip(&["mods/new.jar", "options.txt"]),
            &f.instance(), Some("official"), false, false, None, previous.file_hashes.clone(),
        ).await.unwrap_err();

        assert_eq!(error.to_string().as_str(), "INSTALL_FILE_CONFLICT: [\"mods/extra.JAR\",\"resourcepacks/extra.zip\"]");
        let after: HashMap<_, _> = files_under(&f.instance(), &f.instance()).into_iter()
            .map(|path| (path.clone(), std::fs::read(f.instance().join(path)).unwrap()))
            .collect();
        assert_eq!(before, after);
        assert!(!integrity::verify_integrity(&f.instance(), &previous, false, false, &None).is_valid);
    }

    #[tokio::test]
    async fn a_reinstall_without_path_consent_preserves_a_conflicting_local_file() {
        let f = Fixture::new("reinstall-conflict");
        f.write("mods/shared.jar");

        let error = install_plain_zip(
            &f.zip(&["mods/shared.jar"]), &f.instance(),
            Some("official"), false, false, None, HashMap::new(),
        ).await.unwrap_err();

        assert!(error.is::<InstallFileConflict>());
        assert!(error.to_string().contains("mods/shared.jar"));
        assert_eq!(std::fs::read(f.instance().join("mods/shared.jar")).unwrap(), b"the player's");
        assert!(!f.has(super::super::SET_ASIDE_DIR));
    }

    #[tokio::test]
    async fn protected_paths_are_tracked() {
        let f = Fixture::new("protected");
        let protected = Some(vec!["config/anticheat".to_string()]);

        let managed = install_plain_zip(&f.zip(&["config/anticheat/rules.json"]), &f.instance(), Some("official"), false, false, protected.clone(), HashMap::new())
            .await
            .unwrap();

        assert_eq!(managed, set(&["config/anticheat/rules.json"]));
        let data = integrity::create_integrity_data_from_list(&f.instance(), &managed, None).unwrap();
        assert!(integrity::verify_integrity(&f.instance(), &data, false, false, &protected).is_valid);
    }
}
