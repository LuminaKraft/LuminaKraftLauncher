//! Where the launcher keeps instances, Minecraft files and caches.
//!
//! Default: `<data_dir>/LKLauncher` (`%APPDATA%\LKLauncher` on Windows). The player can
//! pick another folder (e.g. when the Windows user name has accents or the disk is full).
//! The choice is saved in `<default>/data-location.json` and applies on the next start,
//! so the whole app always agrees on one folder while it runs. Logs stay in the default
//! folder so they can always be found.
//!
//! Data is only copied into a folder without launcher data: copying over an older copy
//! mixed old and new files (worlds going back in time, duplicated mods). While the copy
//! runs nothing can install, launch or restore a backup (`is_moving`), and the frontend
//! restarts the launcher right after, so nothing played in between is left behind.
//! If the saved folder is gone (an unplugged USB drive) the default one is used and
//! `describe()` says so.

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

const LOCATION_FILE: &str = "data-location.json";
/// What gets copied to a new data folder
const DATA_DIRS: &[&str] = &["instances", "meta", "caches"];
/// Left in the target while a copy runs, so a retry after an interruption may continue
/// into a folder that already holds (our own, partial) data
const COPY_MARKER: &str = ".lk-copy-in-progress";
/// Where old data found in the default folder is set aside when moving back to it
const SET_ASIDE_PREFIX: &str = "before-move-";

/// True while the data is being copied to a new folder
static MOVING: AtomicBool = AtomicBool::new(false);

pub fn is_moving() -> bool {
    MOVING.load(Ordering::SeqCst)
}

/// Marks the copy as running; dropped (released) on failure. On success the launcher
/// restarts, so it stays set and nothing new starts in the old folder meanwhile.
pub struct MoveGuard {
    keep: bool,
}

impl MoveGuard {
    pub fn acquire() -> Result<Self> {
        if MOVING.swap(true, Ordering::SeqCst) {
            return Err(anyhow!("DATA_LOCATION_BUSY: the folder is already being changed"));
        }
        Ok(Self { keep: false })
    }

    /// Keep blocking installs and launches until the restart
    pub fn keep_until_restart(mut self) {
        self.keep = true;
    }
}

impl Drop for MoveGuard {
    fn drop(&mut self) {
        if !self.keep {
            MOVING.store(false, Ordering::SeqCst);
        }
    }
}

/// Saved folder that could not be found at start (None when everything is fine)
static MISSING_CONFIGURED: OnceLock<Option<PathBuf>> = OnceLock::new();

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct LocationConfig {
    path: Option<String>,
}

/// `<data_dir>/LKLauncher`: the default data folder, which also holds the location file
pub fn default_root() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(fixture) = crate::test_harness::active()? {
        return Ok(fixture.root.clone());
    }
    dirs::data_dir()
        .map(|d| d.join("LKLauncher"))
        .ok_or_else(|| anyhow!("Failed to get app data directory"))
}

fn read_configured(default: &Path) -> Option<PathBuf> {
    let raw = std::fs::read_to_string(default.join(LOCATION_FILE)).ok()?;
    let config: LocationConfig = serde_json::from_str(&raw).ok()?;
    let path = PathBuf::from(config.path?);
    path.is_absolute().then_some(path)
}

/// The configured folder if it exists. A missing one (unplugged drive) must not be
/// recreated empty: the launcher would look like a fresh install and download everything
/// again onto whatever disk now has that letter.
fn pick_root(default: PathBuf, configured: Option<PathBuf>) -> (PathBuf, Option<PathBuf>) {
    match configured {
        Some(path) if path.is_dir() => (path, None),
        Some(missing) => (default, Some(missing)),
        None => (default, None),
    }
}

#[cfg(test)]
tokio::task_local! { pub(crate) static TEST_ROOT: PathBuf; }

/// The launcher data folder for this run (custom one if configured, else the default)
pub fn launcher_root() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(fixture) = crate::test_harness::active()? {
        return Ok(fixture.root.clone());
    }
    #[cfg(test)]
    if let Ok(root) = TEST_ROOT.try_with(Clone::clone) {
        return Ok(root);
    }
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    if let Some(root) = ROOT.get() {
        return Ok(root.clone());
    }
    let default = default_root()?;
    let configured = read_configured(&default);
    Ok(ROOT
        .get_or_init(|| {
            let (root, missing) = pick_root(default, configured);
            if let Some(path) = &missing {
                eprintln!("⚠️ Data folder {} not found: using the default folder", path.display());
            }
            let _ = MISSING_CONFIGURED.set(missing);
            root
        })
        .clone())
}

/// Folder that will be used after the next start (differs from launcher_root() right after a change)
fn configured_root() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(fixture) = crate::test_harness::active()? {
        return Ok(fixture.root.clone());
    }
    let default = default_root()?;
    Ok(read_configured(&default).unwrap_or(default))
}

pub fn validate_active_root(root: &Path) -> Result<()> {
    #[cfg(test)]
    if TEST_ROOT.try_with(|test_root| test_root == root).unwrap_or(false) {
        return Ok(());
    }
    let default = default_root()?;
    let configured = read_configured(&default);
    let (active, _) = pick_root(default, configured);
    if active.canonicalize()? != root.canonicalize()? {
        return Err(anyhow!("DATA_LOCATION_BUSY: restart to use the configured location"));
    }
    Ok(())
}

/// True when the folder already holds launcher data that is not an interrupted copy of ours
fn has_foreign_data(root: &Path) -> bool {
    !root.join(COPY_MARKER).exists()
        && DATA_DIRS.iter().any(|dir| {
            std::fs::read_dir(root.join(dir)).map(|mut entries| entries.next().is_some()).unwrap_or(false)
        })
}

/// Moving back to the default folder: it still has the data from before the first move.
/// It is renamed (never deleted) to `before-move-<stamp>/` so the copy starts clean.
fn set_aside_old_data(root: &Path, stamp: &str) -> Result<()> {
    let aside = root.join(format!("{SET_ASIDE_PREFIX}{stamp}"));
    for dir in DATA_DIRS {
        let path = root.join(dir);
        if path.exists() {
            std::fs::create_dir_all(&aside)?;
            std::fs::rename(&path, aside.join(dir))
                .map_err(|e| anyhow!("Could not set aside the old {}: {}", dir, e))?;
        }
    }
    Ok(())
}

fn same_or_nested(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Check the new folder can hold the launcher data: absolute, writable, not inside the current one
fn validate_new_root(new_root: &Path, current: &Path) -> Result<()> {
    if !new_root.is_absolute() {
        return Err(anyhow!("DATA_LOCATION_INVALID: the folder must be a full path"));
    }
    std::fs::create_dir_all(new_root)
        .map_err(|e| anyhow!("DATA_LOCATION_INVALID: cannot create the folder: {}", e))?;
    let new_canon = new_root.canonicalize()?;
    if let Ok(cur_canon) = current.canonicalize() {
        if new_canon != cur_canon && same_or_nested(&new_canon, &cur_canon) {
            return Err(anyhow!("DATA_LOCATION_INVALID: the new folder can't be inside the current one (or contain it)"));
        }
    }
    let probe = new_root.join(".lk-write-test");
    std::fs::write(&probe, b"ok")
        .map_err(|e| anyhow!("DATA_LOCATION_INVALID: the folder is not writable: {}", e))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

/// Copy instances/meta/caches; files already present with the same size are skipped,
/// so a retry after an interrupted copy continues where it stopped
fn copy_data(from: &Path, to: &Path) -> Result<u64> {
    let mut copied = 0u64;
    for dir in DATA_DIRS {
        let src_dir = from.join(dir);
        if !src_dir.exists() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&src_dir) {
            let entry = entry.map_err(|e| anyhow!("Could not read {}: {}", src_dir.display(), e))?;
            let rel = entry.path().strip_prefix(from)?;
            let dest = to.join(rel);
            if entry.file_type().is_dir() {
                std::fs::create_dir_all(&dest)?;
            } else if entry.file_type().is_file() {
                let size = entry.metadata()?.len();
                if dest.metadata().map(|m| m.len() == size).unwrap_or(false) {
                    continue;
                }
                std::fs::copy(entry.path(), &dest)
                    .map_err(|e| anyhow!("Could not copy {}: {}", rel.display(), e))?;
                copied += size;
            }
        }
    }
    Ok(copied)
}

/// Change the data folder (None = back to the default). The existing data is copied to
/// the new folder first and the old folder is left untouched, so nothing is lost if the
/// copy fails half way. Takes effect after restarting the launcher.
pub fn change_root(new_path: Option<&str>) -> Result<u64> {
    let default = default_root()?;
    let current = launcher_root()?;
    std::fs::create_dir_all(&current)?;
    let store = crate::utils::instance_fs::Directory::root(&current)?;
    let lock = store.lock_file(Path::new(".operations.lock"))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return Err(anyhow!("DATA_LOCATION_BUSY")),
        Err(error) => return Err(error.into()),
    }
    validate_active_root(&current)?;
    crate::utils::install_journal::check_movable(&current.join("temp"))?;
    crate::utils::game_session::check_all(&store, &current)?;
    let new_root = match new_path {
        Some(p) => PathBuf::from(p.trim()),
        None => default.clone(),
    };

    validate_new_root(&new_root, &current)?;
    let copied = if new_root.canonicalize()? != current.canonicalize()? {
        if has_foreign_data(&new_root) {
            if new_root.canonicalize()? == default.canonicalize()? {
                set_aside_old_data(&new_root, &chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string())?;
            } else {
                return Err(anyhow!("DATA_LOCATION_NOT_EMPTY: the folder already has launcher data"));
            }
        }
        let marker = new_root.join(COPY_MARKER);
        std::fs::write(&marker, b"")?;
        let copied = copy_data(&current, &new_root)?;
        let _ = std::fs::remove_file(marker);
        copied
    } else {
        0
    };

    // Written only after a complete copy
    std::fs::create_dir_all(&default)?;
    let is_default = new_root.canonicalize()? == default.canonicalize()?;
    let config = LocationConfig { path: if is_default { None } else { Some(new_root.to_string_lossy().into_owned()) } };
    std::fs::write(default.join(LOCATION_FILE), serde_json::to_string_pretty(&config)?)?;
    Ok(copied)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataLocation {
    current: String,
    default: String,
    next_start: String,
    is_custom: bool,
    /// Saved folder that was not found at start (the default one is used instead)
    missing: Option<String>,
}

pub fn describe() -> Result<DataLocation> {
    let default = default_root()?;
    let current = launcher_root()?;
    let missing = MISSING_CONFIGURED.get().cloned().flatten();
    Ok(DataLocation {
        is_custom: current != default,
        current: current.to_string_lossy().into_owned(),
        default: default.to_string_lossy().into_owned(),
        // While the saved folder is missing, the next start will look for it again
        next_start: if missing.is_some() { current.to_string_lossy().into_owned() } else { configured_root()?.to_string_lossy().into_owned() },
        missing: missing.map(|p| p.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-paths-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copies_launcher_data_and_skips_what_is_already_there() {
        let from = temp("from");
        let to = temp("to");
        std::fs::create_dir_all(from.join("instances/pack/mods")).unwrap();
        std::fs::write(from.join("instances/pack/mods/a.jar"), b"12345").unwrap();
        std::fs::create_dir_all(from.join("meta/versions")).unwrap();
        std::fs::write(from.join("meta/versions/1.json"), b"{}").unwrap();
        std::fs::write(from.join("data-location.json"), b"{}").unwrap(); // not copied

        assert_eq!(copy_data(&from, &to).unwrap(), 7);
        assert!(to.join("instances/pack/mods/a.jar").exists());
        assert!(to.join("meta/versions/1.json").exists());
        assert!(!to.join("data-location.json").exists());
        // Second run copies nothing new
        assert_eq!(copy_data(&from, &to).unwrap(), 0);

        let _ = std::fs::remove_dir_all(&from);
        let _ = std::fs::remove_dir_all(&to);
    }

    #[test]
    fn a_missing_saved_folder_falls_back_to_the_default() {
        let default = temp("default");
        let there = temp("there");
        assert_eq!(pick_root(default.clone(), Some(there.clone())), (there.clone(), None));
        let gone = there.join("unplugged");
        assert_eq!(pick_root(default.clone(), Some(gone.clone())), (default.clone(), Some(gone)));
        assert_eq!(pick_root(default.clone(), None), (default.clone(), None));
        let _ = std::fs::remove_dir_all(&default);
        let _ = std::fs::remove_dir_all(&there);
    }

    #[test]
    fn only_folders_without_launcher_data_are_copied_into() {
        let root = temp("foreign");
        assert!(!has_foreign_data(&root));
        std::fs::create_dir_all(root.join("instances")).unwrap();
        assert!(!has_foreign_data(&root), "an empty instances/ is fine");
        std::fs::create_dir_all(root.join("instances/old-pack")).unwrap();
        assert!(has_foreign_data(&root));
        // Our own interrupted copy may be continued
        std::fs::write(root.join(COPY_MARKER), b"").unwrap();
        assert!(!has_foreign_data(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_data_in_the_default_folder_is_set_aside_not_deleted() {
        let root = temp("aside");
        std::fs::create_dir_all(root.join("instances/pack/saves")).unwrap();
        std::fs::write(root.join("instances/pack/saves/level.dat"), b"old").unwrap();
        std::fs::write(root.join(LOCATION_FILE), b"{}").unwrap();
        set_aside_old_data(&root, "2026-12-01_00-00-00").unwrap();
        assert!(!root.join("instances").exists());
        assert!(!has_foreign_data(&root));
        let kept = root.join("before-move-2026-12-01_00-00-00/instances/pack/saves/level.dat");
        assert_eq!(std::fs::read(kept).unwrap(), b"old");
        assert!(root.join(LOCATION_FILE).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_folders_inside_the_current_one() {
        let current = temp("current");
        assert!(validate_new_root(&current.join("sub"), &current).is_err());
        assert!(validate_new_root(Path::new("relative/path"), &current).is_err());
        let other = temp("other");
        assert!(validate_new_root(&other, &current).is_ok());
        let _ = std::fs::remove_dir_all(&current);
        let _ = std::fs::remove_dir_all(&other);
    }
}
