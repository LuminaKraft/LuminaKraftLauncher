//! A modpack that is just a ZIP of the instance folder: no `manifest.json` nor
//! `modrinth.index.json`, so the archive itself is the list of what the pack installs.

use anyhow::{anyhow, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::modrinth::processor::{cleanup_old_vs_new, cleanup_unauthorized_files};
use super::{extract_zip, integrity, move_dir_contents, set_aside_unlisted_files};

/// Install a plain ZIP into the instance and return the files the pack owns, which become the
/// integrity list. Without it an official pack rejected all of its own mods at launch.
///
/// The cleanup arguments mean the same as in the Modrinth and CurseForge processors.
#[allow(clippy::too_many_arguments)]
pub async fn install_plain_zip(
    zip_path: &Path,
    instance_dir: &Path,
    category: Option<&str>,
    allow_custom_mods: bool,
    allow_custom_resourcepacks: bool,
    custom_protected_paths: Option<Vec<String>>,
    old_installed_files: Option<HashSet<String>>,
    is_legacy_instance: bool,
) -> Result<HashSet<String>> {
    let zip_path = zip_path.to_path_buf();
    let instance_dir = instance_dir.to_path_buf();
    let is_managed = matches!(category, Some("official" | "partner"));
    tokio::task::spawn_blocking(move || {
        // Extracted aside first: the old files are only cleaned up once the new ones are known
        let temp = TempDir(instance_dir.join(format!("temp_extract_{}", chrono::Utc::now().timestamp_millis())));
        remove_old_temp_dirs(&instance_dir);
        extract_zip(&zip_path, &temp.0)?;

        let protected = integrity::sanitize_protected_paths(&custom_protected_paths);
        let mut expected: HashSet<String> = files_under(&temp.0, &temp.0)
            .into_iter()
            .filter(|path| is_pack_file(path, &protected))
            .collect();

        if is_legacy_instance {
            let moved = set_aside_unlisted_files(&instance_dir, &expected);
            println!("🧹 [ZIP] Set aside {} files in {}/", moved, super::SET_ASIDE_DIR);
        } else if let Some(old) = &old_installed_files {
            let removed = cleanup_old_vs_new(old, &expected, &instance_dir);
            println!("🧹 [ZIP] Update cleanup: removed {} old files", removed);
        }

        let (mods, resourcepacks) = (is_managed && !allow_custom_mods, is_managed && !allow_custom_resourcepacks);
        if mods || resourcepacks {
            cleanup_unauthorized_files(&instance_dir, &expected, mods, resourcepacks, &custom_protected_paths)?;
        }

        move_dir_contents(&temp.0, &instance_dir)?;

        // Whatever sits in a protected path is verified at launch, so it is tracked too
        for dir in &protected {
            expected.extend(files_under(&instance_dir.join(dir), &instance_dir));
        }
        Ok(expected)
    })
    .await
    .map_err(|e| anyhow!("Install task panicked: {}", e))?
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        // Not fatal (antivirus lock): leftovers are swept by the next install
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn remove_old_temp_dirs(instance_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(instance_dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with("temp_extract") {
            let _ = std::fs::remove_dir_all(entry.path());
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

        async fn install(&self, files: &[&str], category: &str, allow: bool, old: Option<HashSet<String>>) -> HashSet<String> {
            install_plain_zip(&self.zip(files), &self.instance(), Some(category), allow, allow, None, old, false)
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
            .install(&["mods/a.jar", "resourcepacks/r.zip", "config/c.toml", "minecraftinstance.json"], "official", false, None)
            .await;

        assert_eq!(managed, set(&["mods/a.jar", "resourcepacks/r.zip"]));
        assert!(f.has("config/c.toml"));
        let data = integrity::create_integrity_data_from_list(&f.instance(), &managed, None).unwrap();
        assert!(integrity::verify_integrity(&f.instance(), &data, false, false, &None).is_valid);
        assert!(std::fs::read_dir(f.instance()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("temp_extract")));
    }

    #[tokio::test]
    async fn an_update_removes_the_mods_the_pack_dropped_and_keeps_the_players() {
        let f = Fixture::new("update");
        let old = f.install(&["mods/old.jar", "mods/kept.jar"], "community", true, None).await;
        f.write("mods/own.jar");
        f.write("options.txt");

        let new = f.install(&["mods/kept.jar", "mods/new.jar", "options.txt"], "community", true, Some(old)).await;

        assert_eq!(new, set(&["mods/kept.jar", "mods/new.jar"]));
        assert!(!f.has("mods/old.jar"));
        assert!(f.has("mods/own.jar"));
        assert_eq!(std::fs::read(f.instance().join("options.txt")).unwrap(), b"the player's");
    }

    /// The instances installed before the list existed have it empty
    #[tokio::test]
    async fn an_official_pack_without_custom_mods_removes_unlisted_ones() {
        let f = Fixture::new("managed");
        f.write("mods/extra.jar");

        f.install(&["mods/a.jar"], "official", false, Some(HashSet::new())).await;

        assert!(f.has("mods/a.jar"));
        assert!(!f.has("mods/extra.jar"));
    }

    #[tokio::test]
    async fn a_reinstall_sets_unlisted_mods_aside() {
        let f = Fixture::new("legacy");
        f.write("mods/own.jar");

        install_plain_zip(&f.zip(&["mods/a.jar"]), &f.instance(), Some("official"), false, false, None, None, true)
            .await
            .unwrap();

        assert!(!f.has("mods/own.jar"));
        assert!(f.has(super::super::SET_ASIDE_DIR));
    }

    #[tokio::test]
    async fn protected_paths_are_tracked() {
        let f = Fixture::new("protected");
        let protected = Some(vec!["config/anticheat".to_string()]);

        let managed = install_plain_zip(&f.zip(&["config/anticheat/rules.json"]), &f.instance(), Some("official"), false, false, protected.clone(), None, false)
            .await
            .unwrap();

        assert_eq!(managed, set(&["config/anticheat/rules.json"]));
        let data = integrity::create_integrity_data_from_list(&f.instance(), &managed, None).unwrap();
        assert!(integrity::verify_integrity(&f.instance(), &data, false, false, &protected).is_valid);
    }
}
