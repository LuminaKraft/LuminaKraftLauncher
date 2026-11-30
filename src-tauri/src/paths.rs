//! Where the launcher keeps instances, Minecraft files and caches.
//!
//! Default: `<data_dir>/LKLauncher` (`%APPDATA%\LKLauncher` on Windows). The player can
//! pick another folder (e.g. when the Windows user name has accents or the disk is full).
//! The choice is saved in `<default>/data-location.json` and applies on the next start,
//! so the whole app always agrees on one folder while it runs. Logs stay in the default
//! folder so they can always be found.

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const LOCATION_FILE: &str = "data-location.json";
/// What gets copied to a new data folder
const DATA_DIRS: &[&str] = &["instances", "meta", "caches"];

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct LocationConfig {
    path: Option<String>,
}

/// `<data_dir>/LKLauncher`: the default data folder, which also holds the location file
pub fn default_root() -> Result<PathBuf> {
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

/// The launcher data folder for this run (custom one if configured, else the default)
pub fn launcher_root() -> Result<PathBuf> {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    if let Some(root) = ROOT.get() {
        return Ok(root.clone());
    }
    let default = default_root()?;
    let root = read_configured(&default).unwrap_or(default);
    Ok(ROOT.get_or_init(|| root).clone())
}

/// Folder that will be used after the next start (differs from launcher_root() right after a change)
fn configured_root() -> Result<PathBuf> {
    let default = default_root()?;
    Ok(read_configured(&default).unwrap_or(default))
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
    let new_root = match new_path {
        Some(p) => PathBuf::from(p.trim()),
        None => default.clone(),
    };

    validate_new_root(&new_root, &current)?;
    let copied = if new_root.canonicalize()? != current.canonicalize()? {
        copy_data(&current, &new_root)?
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
}

pub fn describe() -> Result<DataLocation> {
    let default = default_root()?;
    let current = launcher_root()?;
    Ok(DataLocation {
        is_custom: current != default,
        current: current.to_string_lossy().into_owned(),
        default: default.to_string_lossy().into_owned(),
        next_start: configured_root()?.to_string_lossy().into_owned(),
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
