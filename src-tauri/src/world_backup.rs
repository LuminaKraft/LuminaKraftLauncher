//! World backups: a ZIP of an instance's `saves/` before an update or reinstall.
//!
//! Updates and reinstalls rewrite the instance from the modpack. They do not delete
//! `saves/` today, but a modpack that ships `saves/` in its overrides would overwrite
//! the player's worlds, and an interrupted install can leave things half-written.
//! Backups live outside the instance (`<data>/backups/worlds/<modpack_id>/`) so they
//! also survive an uninstall. Only the newest `KEEP` are kept.
//!
//! Each backup stores a fingerprint of the worlds (paths, sizes, modification times)
//! as its ZIP comment. When the worlds have not changed since the newest backup no new
//! one is made: otherwise a few repairs in a row would push the only good copy out.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use zip::write::SimpleFileOptions;

/// Backups kept per modpack
pub const KEEP: usize = 3;
/// Free space left on the disk after a backup, on top of the worlds' size
const SPACE_MARGIN: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldBackup {
    /// File name, e.g. "2026-11-30_18-05-12.zip" (also its creation time)
    pub name: String,
    pub bytes: u64,
}

/// `<data>/backups/worlds/<modpack_id>`
pub fn backups_dir(launcher_root: &Path, modpack_id: &str) -> PathBuf {
    launcher_root.join("backups").join("worlds").join(modpack_id)
}

/// Only names this module creates are accepted (no paths, no other files)
pub fn is_backup_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".zip") else { return false };
    !stem.is_empty() && stem.len() <= 40 && stem.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_')
}

/// Total size of the regular files under `dir` (0 if it does not exist)
fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Fingerprint of the worlds: every file's path, size and modification time.
/// Cheap (no file is read) and changes as soon as the game saves anything.
fn fingerprint(saves: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut lines: Vec<String> = walkdir::WalkDir::new(saves)
        .min_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let rel = e.path().strip_prefix(saves).ok()?.to_string_lossy().replace('\\', "/");
            Some(format!("{rel}\t{}\t{modified}", meta.len()))
        })
        .collect();
    lines.sort();
    format!("lk-saves-v1:{}", hex::encode(Sha256::digest(lines.join("\n").as_bytes())))
}

/// Fingerprint stored in a backup (empty for backups made before fingerprints existed)
fn stored_fingerprint(zip_path: &Path) -> String {
    File::open(zip_path)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .map(|a| String::from_utf8_lossy(a.comment()).into_owned())
        .unwrap_or_default()
}

/// Zips `<instance>/saves` into `backups_dir`, then keeps only the newest `keep`.
/// `Ok(None)` when there is nothing to save, or when the newest backup already holds
/// exactly these worlds. `free_bytes` is the free space on the backups disk (None =
/// unknown, don't check). Setting `stop` aborts the backup and removes the partial file.
pub fn backup_saves(
    instance_dir: &Path,
    backups_dir: &Path,
    keep: usize,
    stamp: &str,
    free_bytes: Option<u64>,
    stop: &AtomicBool,
) -> Result<Option<WorldBackup>> {
    let saves = instance_dir.join("saves");
    let size = dir_size(&saves);
    if size == 0 {
        return Ok(None);
    }
    let print = fingerprint(&saves);
    if let Some(newest) = list_backups(backups_dir).first() {
        if stored_fingerprint(&backups_dir.join(&newest.name)) == print {
            println!("💾 Worlds unchanged since backup {}: no new copy", newest.name);
            return Ok(None);
        }
    }
    if let Some(free) = free_bytes {
        if free < size + SPACE_MARGIN {
            return Err(anyhow!("WORLD_BACKUP_NO_SPACE"));
        }
    }
    fs::create_dir_all(backups_dir).with_context(|| format!("creating {}", backups_dir.display()))?;

    let mut name = format!("{stamp}.zip");
    let mut n = 1;
    while backups_dir.join(&name).exists() {
        n += 1;
        name = format!("{stamp}-{n}.zip");
    }
    let final_path = backups_dir.join(&name);
    let part = backups_dir.join(format!("{name}.part"));

    let result = write_zip(&saves, &part, &print, stop);
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, &final_path)?;
    prune(backups_dir, keep);

    let bytes = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
    Ok(Some(WorldBackup { name, bytes }))
}

fn write_zip(saves: &Path, out: &Path, comment: &str, stop: &AtomicBool) -> Result<()> {
    let mut zip = zip::ZipWriter::new(File::create(out)?);
    zip.set_comment(comment)?;
    let base = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for entry in walkdir::WalkDir::new(saves).min_depth(1) {
        if stop.load(Ordering::Relaxed) {
            return Err(anyhow!("WORLD_BACKUP_CANCELLED"));
        }
        let entry = entry?;
        let rel = entry.path().strip_prefix(saves)?.to_string_lossy().replace('\\', "/");
        if entry.file_type().is_dir() {
            zip.add_directory(format!("{rel}/"), base)?;
        } else if entry.file_type().is_file() {
            let len = entry.metadata()?.len();
            zip.start_file(rel, base.large_file(len >= u32::MAX as u64))?;
            io::copy(&mut File::open(entry.path())?, &mut zip)?;
        }
    }
    zip.finish()?.flush()?;
    Ok(())
}

/// Newest first
pub fn list_backups(backups_dir: &Path) -> Vec<WorldBackup> {
    let mut list: Vec<WorldBackup> = fs::read_dir(backups_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata().ok()?;
            (meta.is_file() && is_backup_name(&name)).then_some(WorldBackup { name, bytes: meta.len() })
        })
        .collect();
    // Names are timestamps, so sorting by name sorts by date
    list.sort_by(|a, b| b.name.cmp(&a.name));
    list
}

fn prune(backups_dir: &Path, keep: usize) {
    for old in list_backups(backups_dir).into_iter().skip(keep) {
        let _ = fs::remove_file(backups_dir.join(old.name));
    }
}

/// Replaces `<instance>/saves` with the backup. The current worlds are not deleted:
/// they are renamed to `saves.before-restore-<stamp>`. Entries with unsafe paths
/// (absolute, `..`) are refused, so a bad ZIP can't write outside `saves/`.
pub fn restore_backup(instance_dir: &Path, backups_dir: &Path, name: &str, stamp: &str) -> Result<()> {
    if !is_backup_name(name) {
        return Err(anyhow!("WORLD_BACKUP_INVALID_NAME"));
    }
    let zip_path = backups_dir.join(name);
    let mut archive = zip::ZipArchive::new(File::open(&zip_path).map_err(|_| anyhow!("WORLD_BACKUP_NOT_FOUND"))?)?;

    let staging = instance_dir.join(format!("saves.restoring-{stamp}"));
    let _ = fs::remove_dir_all(&staging);
    let extracted = (|| -> Result<()> {
        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let rel = file.enclosed_name().ok_or_else(|| anyhow!("WORLD_BACKUP_UNSAFE_PATH"))?;
            let out = staging.join(rel);
            if file.is_dir() {
                fs::create_dir_all(&out)?;
            } else {
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent)?;
                }
                io::copy(&mut file, &mut File::create(&out)?)?;
            }
        }
        Ok(())
    })();
    if let Err(e) = extracted {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    fs::create_dir_all(&staging)?;

    let saves = instance_dir.join("saves");
    if saves.exists() {
        fs::rename(&saves, instance_dir.join(format!("{BEFORE_RESTORE_PREFIX}{stamp}")))?;
    }
    fs::rename(&staging, &saves)?;
    prune_before_restore(instance_dir, KEEP);
    Ok(())
}

const BEFORE_RESTORE_PREFIX: &str = "saves.before-restore-";

/// Each restore keeps the replaced worlds as `saves.before-restore-<stamp>`; without a
/// limit they piled up (a full copy of the worlds each). The newest `keep` stay.
fn prune_before_restore(instance_dir: &Path, keep: usize) {
    let mut old: Vec<String> = fs::read_dir(instance_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(BEFORE_RESTORE_PREFIX))
        .collect();
    // Stamps sort by date; newest first
    old.sort_by(|a, b| b.cmp(a));
    for name in old.into_iter().skip(keep) {
        let _ = fs::remove_dir_all(instance_dir.join(name));
    }
}

/// "2026-11-30_18-05-12" in local time
pub fn now_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-world-backup-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_world(instance: &Path, world: &str, data: &[u8]) {
        let dir = instance.join("saves").join(world).join("region");
        fs::create_dir_all(&dir).unwrap();
        fs::write(instance.join("saves").join(world).join("level.dat"), data).unwrap();
        fs::write(dir.join("r.0.0.mca"), data).unwrap();
    }

    #[test]
    fn names_are_only_our_timestamps() {
        assert!(is_backup_name("2026-11-30_18-05-12.zip"));
        assert!(is_backup_name("2026-11-30_18-05-12-2.zip"));
        for bad in ["../x.zip", "a/b.zip", "a\\b.zip", ".zip", "2026.zip.part", "evil.exe", "saves.zip"] {
            assert!(!is_backup_name(bad), "{bad}");
        }
    }

    #[test]
    fn no_saves_means_no_backup() {
        let root = temp("empty");
        let backups = root.join("backups");
        assert_eq!(backup_saves(&root, &backups, KEEP, "2026-01-01_00-00-00", None, &AtomicBool::new(false)).unwrap(), None);
        fs::create_dir_all(root.join("saves")).unwrap();
        assert_eq!(backup_saves(&root, &backups, KEEP, "2026-01-01_00-00-00", None, &AtomicBool::new(false)).unwrap(), None);
        assert!(!backups.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_then_restore_brings_the_worlds_back_and_keeps_the_current_ones() {
        let root = temp("roundtrip");
        let instance = root.join("instance");
        let backups = root.join("backups");
        make_world(&instance, "Mundo Uno", b"original");

        let made = backup_saves(&instance, &backups, KEEP, "2026-01-01_00-00-00", None, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(made.name, "2026-01-01_00-00-00.zip");
        assert!(made.bytes > 0);
        assert!(!backups.join("2026-01-01_00-00-00.zip.part").exists());

        // The update breaks the world
        fs::write(instance.join("saves/Mundo Uno/level.dat"), b"broken").unwrap();
        restore_backup(&instance, &backups, &made.name, "2026-01-02_00-00-00").unwrap();

        assert_eq!(fs::read(instance.join("saves/Mundo Uno/level.dat")).unwrap(), b"original");
        assert_eq!(fs::read(instance.join("saves/Mundo Uno/region/r.0.0.mca")).unwrap(), b"original");
        let kept = instance.join("saves.before-restore-2026-01-02_00-00-00/Mundo Uno/level.dat");
        assert_eq!(fs::read(kept).unwrap(), b"broken");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_newest_backups_are_kept() {
        let root = temp("prune");
        let backups = root.join("backups");
        for day in 1..=5 {
            // The worlds change between backups (the size too, so the test doesn't
            // depend on the file system's time resolution)
            make_world(&root, "w", "x".repeat(day).as_bytes());
            backup_saves(&root, &backups, 3, &format!("2026-01-0{day}_00-00-00"), None, &AtomicBool::new(false)).unwrap();
        }
        let names: Vec<String> = list_backups(&backups).into_iter().map(|b| b.name).collect();
        assert_eq!(names, ["2026-01-05_00-00-00.zip", "2026-01-04_00-00-00.zip", "2026-01-03_00-00-00.zip"]);
        // Same second twice: a new name, nothing overwritten
        make_world(&root, "w", b"changed again");
        let again = backup_saves(&root, &backups, 3, "2026-01-05_00-00-00", None, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(again.name, "2026-01-05_00-00-00-2.zip");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unchanged_worlds_do_not_push_the_good_copy_out() {
        let root = temp("unchanged");
        let backups = root.join("backups");
        make_world(&root, "w", b"good");
        let first = backup_saves(&root, &backups, 3, "2026-01-01_00-00-00", None, &AtomicBool::new(false)).unwrap();
        assert!(first.is_some());
        // Three repairs in a row without playing: no new copies
        for day in 2..=4 {
            let again = backup_saves(&root, &backups, 3, &format!("2026-01-0{day}_00-00-00"), None, &AtomicBool::new(false)).unwrap();
            assert_eq!(again, None);
        }
        let names: Vec<String> = list_backups(&backups).into_iter().map(|b| b.name).collect();
        assert_eq!(names, ["2026-01-01_00-00-00.zip"]);
        // Played in between: a new copy
        make_world(&root, "w", b"played more");
        assert!(backup_saves(&root, &backups, 3, "2026-01-05_00-00-00", None, &AtomicBool::new(false)).unwrap().is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stopped_backup_leaves_nothing_behind() {
        let root = temp("stopped");
        let backups = root.join("backups");
        make_world(&root, "w", b"data");
        let err = backup_saves(&root, &backups, 3, "2026-01-01_00-00-00", None, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(err.to_string(), "WORLD_BACKUP_CANCELLED");
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_newest_replaced_worlds_are_kept_after_restores() {
        let root = temp("before-restore");
        let instance = root.join("instance");
        let backups = root.join("backups");
        make_world(&instance, "w", b"v0");
        let made = backup_saves(&instance, &backups, KEEP, "2026-01-01_00-00-00", None, &AtomicBool::new(false)).unwrap().unwrap();
        for day in 2..=6 {
            restore_backup(&instance, &backups, &made.name, &format!("2026-01-0{day}_00-00-00")).unwrap();
        }
        let mut left: Vec<String> = fs::read_dir(&instance).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(BEFORE_RESTORE_PREFIX))
            .collect();
        left.sort();
        assert_eq!(left, [
            "saves.before-restore-2026-01-04_00-00-00",
            "saves.before-restore-2026-01-05_00-00-00",
            "saves.before-restore-2026-01-06_00-00-00",
        ]);
        assert!(instance.join("saves/w/level.dat").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_when_the_disk_is_too_full() {
        let root = temp("space");
        make_world(&root, "w", b"some data");
        let err = backup_saves(&root, &root.join("backups"), KEEP, "2026-01-01_00-00-00", Some(10), &AtomicBool::new(false)).unwrap_err();
        assert_eq!(err.to_string(), "WORLD_BACKUP_NO_SPACE");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_zip_with_unsafe_paths_is_refused_and_saves_stay() {
        let root = temp("zipslip");
        let instance = root.join("instance");
        let backups = root.join("backups");
        make_world(&instance, "w", b"mine");
        fs::create_dir_all(&backups).unwrap();
        let mut zip = zip::ZipWriter::new(File::create(backups.join("2026-01-01_00-00-00.zip")).unwrap());
        zip.start_file("../../evil.txt", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"pwned").unwrap();
        zip.finish().unwrap();

        let err = restore_backup(&instance, &backups, "2026-01-01_00-00-00.zip", "2026-01-02_00-00-00").unwrap_err();
        assert_eq!(err.to_string(), "WORLD_BACKUP_UNSAFE_PATH");
        assert!(!root.join("evil.txt").exists());
        assert_eq!(fs::read(instance.join("saves/w/level.dat")).unwrap(), b"mine");
        assert!(!instance.join("saves.restoring-2026-01-02_00-00-00").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_refuses_names_it_did_not_create() {
        let root = temp("badname");
        let err = restore_backup(&root, &root, "../../etc.zip", "s").unwrap_err();
        assert_eq!(err.to_string(), "WORLD_BACKUP_INVALID_NAME");
        let _ = fs::remove_dir_all(&root);
    }
}
