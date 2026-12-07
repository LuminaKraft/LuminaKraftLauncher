pub fn is_personal_directory_file(relative: &std::path::Path) -> bool {
    relative.iter().next().and_then(|name| name.to_str()).is_some_and(|name| {
        ["saves", "screenshots", "journeymap", "xaerominimap", "xaeroworldmap"]
            .iter().any(|directory| name.eq_ignore_ascii_case(directory))
    })
}

pub mod curseforge;
pub mod modrinth;
pub mod plain;
pub mod extraction;
pub mod integrity;
pub mod layout;
pub mod tiers;
 
pub use extraction::extract_zip;

/// Manifest of a modpack file, as the raw JSON text
#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestText {
    /// `modrinth.index.json` (a `.mrpack`) rather than CurseForge's `manifest.json`
    pub is_modrinth: bool,
    pub manifest: String,
    /// Mods and resource packs the pack already brings in its overrides folder, listed as
    /// `overrides/…` whatever the folder is called in the manifest
    pub override_files: Vec<String>,
}

/// Biggest manifest accepted. A pack with hundreds of mods is well under 2 MB.
const MAX_MANIFEST_BYTES: u64 = 20 * 1024 * 1024;

/// Read just the manifest out of a modpack ZIP / `.mrpack`, looking it up by name in the
/// archive's index. Importing used to read the whole file (hundreds of MB, sometimes GB) into
/// the web view's memory only to look at this one small file.
pub fn read_manifest_text(zip_path: &std::path::Path) -> anyhow::Result<ManifestText> {
    read_manifest(zip_path, ManifestPurpose::Preview)?
        .ok_or_else(|| anyhow::anyhow!("No manifest found in ZIP file (expected manifest.json or modrinth.index.json)"))
}

enum ManifestPurpose {
    Preview,
    Detect,
}

pub fn detect_modrinth(zip_path: &std::path::Path) -> anyhow::Result<Option<bool>> {
    Ok(read_manifest(zip_path, ManifestPurpose::Detect)?.map(|text| text.is_modrinth))
}

fn read_manifest(zip_path: &std::path::Path, purpose: ManifestPurpose) -> anyhow::Result<Option<ManifestText>> {
    use std::io::Read;
    let file = std::fs::File::open(zip_path)
        .map_err(|e| anyhow::anyhow!("Could not open {}: {}", zip_path.display(), e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| anyhow::anyhow!("Not a valid ZIP file ({}): {}", zip_path.display(), e))?;

    for (name, is_modrinth) in [("modrinth.index.json", true), ("manifest.json", false)] {
        let Ok(entry) = archive.by_name(name) else { continue };
        if entry.size() > MAX_MANIFEST_BYTES {
            return Err(anyhow::anyhow!("The manifest in the ZIP is too big ({} bytes)", entry.size()));
        }
        let mut manifest = String::new();
        let read = entry
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_string(&mut manifest);
        if manifest.len() as u64 > MAX_MANIFEST_BYTES {
            anyhow::bail!("The manifest in the ZIP is too big (limit {} bytes)", MAX_MANIFEST_BYTES);
        }
        if read.is_err() && matches!(purpose, ManifestPurpose::Detect) {
            continue;
        }
        read.map_err(|e| anyhow::anyhow!("Could not read {} from the ZIP: {}", name, e))?;
        let override_files = match purpose {
            ManifestPurpose::Detect => Vec::new(),
            ManifestPurpose::Preview => {
                let folder = if is_modrinth { "overrides".to_owned() } else { layout::declared_overrides(&manifest) };
                archive
                    .file_names().collect::<std::result::Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter(|name| !name.ends_with('/'))
                    .filter(|name| layout::is_inside(name, &folder))
                    .map(|name| name[folder.len() + 1..].to_owned())
                    .filter(|rest| rest.starts_with("mods/") || rest.starts_with("resourcepacks/"))
                    .map(|rest| format!("overrides/{rest}"))
                    .collect()
            }
        };
        return Ok(Some(ManifestText { is_modrinth, manifest, override_files }));
    }
    Ok(None)
}

#[cfg(test)]
mod manifest_tests {
    use super::*;
    use std::io::Write;

    fn zip_with(dir: &std::path::Path, name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (entry, content) in files {
            zip.start_file(*entry, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-manifest-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_a_modrinth_manifest_before_a_curseforge_one() {
        let dir = temp("mr");
        let path = zip_with(&dir, "pack.mrpack", &[("overrides/x.txt", "x"), ("modrinth.index.json", "{\"name\":\"A\"}")]);
        assert_eq!(read_manifest_text(&path).unwrap(), ManifestText { is_modrinth: true, manifest: "{\"name\":\"A\"}".into(), override_files: vec![] });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_install_format_and_rejects_large_manifests() {
        let dir = temp("detect");
        let oversized = "x".repeat(MAX_MANIFEST_BYTES as usize + 1);
        for (name, expected) in [("manifest.json", false), ("modrinth.index.json", true)] {
            let path = zip_with(&dir, "pack.zip", &[(name, "{}")]);
            assert_eq!(detect_modrinth(&path).unwrap(), Some(expected));
            let path = zip_with(&dir, "large.zip", &[(name, &oversized)]);
            assert!(detect_modrinth(&path).unwrap_err().to_string().contains("too big"));
        }
        let both = zip_with(&dir, "both.zip", &[("manifest.json", "{}"), ("modrinth.index.json", "{}")]);
        assert_eq!(detect_modrinth(&both).unwrap(), Some(true));
        let plain = zip_with(&dir, "plain.zip", &[("readme.txt", "ok")]);
        assert_eq!(detect_modrinth(&plain).unwrap(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_modrinth_utf8_falls_back_only_during_install_detection() {
        let dir = temp("invalid-utf8");
        let path = dir.join("pack.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("modrinth.index.json", options).unwrap();
        zip.write_all(&[0xff]).unwrap();
        zip.start_file("manifest.json", options).unwrap();
        zip.write_all(b"{}").unwrap();
        drop(zip.finish().unwrap());

        assert_eq!(detect_modrinth(&path).unwrap(), Some(false));
        let error = read_manifest_text(&path).unwrap_err().to_string();
        assert!(error.contains("Could not read modrinth.index.json"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lists_the_mods_and_resourcepacks_the_pack_brings() {
        let dir = temp("overrides");
        let path = zip_with(&dir, "pack.zip", &[
            ("manifest.json", "{}"),
            ("overrides/mods/a.jar", "a"),
            ("overrides/resourcepacks/b.zip", "b"),
            ("overrides/config/c.toml", "c"),
            ("mods/d.jar", "d"),
        ]);
        let mut files = read_manifest_text(&path).unwrap().override_files;
        files.sort();
        assert_eq!(files, ["overrides/mods/a.jar", "overrides/resourcepacks/b.zip"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_a_curseforge_manifest() {
        let dir = temp("cf");
        let path = zip_with(&dir, "pack.zip", &[("manifest.json", "{\"name\":\"B\"}")]);
        let read = read_manifest_text(&path).unwrap();
        assert!(!read.is_modrinth);
        assert_eq!(read.manifest, "{\"name\":\"B\"}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_so_when_there_is_no_manifest_or_the_file_is_not_a_zip() {
        let dir = temp("none");
        let empty = zip_with(&dir, "plain.zip", &[("readme.txt", "hi")]);
        assert!(read_manifest_text(&empty).unwrap_err().to_string().contains("No manifest found"));
        let fake = dir.join("fake.zip");
        std::fs::write(&fake, b"not a zip").unwrap();
        assert!(read_manifest_text(&fake).unwrap_err().to_string().contains("Not a valid ZIP"));
        assert!(read_manifest_text(&dir.join("missing.zip")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Player settings the modpack may ship as a default. They are copied on the first
/// install only: an update must not reset the player's keybinds, video settings or
/// server list.
pub fn is_player_settings_file(relative: &std::path::Path) -> bool {
    const FILES: &[&str] = &["options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat"];
    relative.components().count() == 1
        && relative
            .to_str()
            .map(|name| FILES.contains(&name.to_lowercase().as_str()))
            .unwrap_or(false)
}

/// A path from a modpack manifest is only used if it stays inside the instance: relative,
/// no `..`, no drive (`C:`), no empty or `.` parts. Modrinth's spec requires the same; a
/// `.mrpack` with `"path": "../../…/Startup/x.exe"` would otherwise write outside it.
pub fn is_safe_relative_path(raw: &str) -> bool {
    let path = raw.replace('\\', "/");
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(':')
        && !path.contains('\0')
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A single file name that stays in the folder it is joined to: no separators, drive or `..`
pub(crate) fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
}

/// `instance.json` is the launcher's own record of an instance (its id and the files the next
/// update may delete), so a modpack must not provide it. Windows also opens it as
/// `Instance.JSON` or `instance.json.`
pub(crate) fn is_instance_metadata_name(path: &str) -> bool {
    path.trim_end_matches(['.', ' ']).eq_ignore_ascii_case("instance.json")
}

/// Put the files of a modpack's `overrides/` folder into the instance (in parallel).
///
/// They are MOVED, not copied: `src` is a temporary folder inside the instance (the same
/// volume), so a rename is instant and avoids writing every config, script and texture twice.
/// If a rename is refused (a locked file) it falls back to copy + delete. Files that are the
/// player's own settings (see `is_player_settings_file`) are left alone when they already exist.
/// Failures are collected instead of ignored: a config or mod that silently fails to arrive
/// (antivirus lock, full disk, OneDrive placeholder) leaves the player with a broken install.
pub fn move_dir_contents(src: &std::path::Path, dst: &std::path::Path) -> anyhow::Result<()> {
    use rayon::prelude::*;
    use walkdir::WalkDir;

    if !src.is_dir() {
        return Err(anyhow::anyhow!("{} is not a directory", src.display()));
    }

    let entries: Vec<_> = WalkDir::new(src).into_iter().filter_map(|e| e.ok()).collect();

    let failures: Vec<String> = entries
        .into_par_iter()
        .filter_map(|entry| {
            let src_path = entry.path();
            if !src_path.is_file() {
                return None;
            }
            let relative = src_path.strip_prefix(src).ok()?;
            if relative.to_str().is_some_and(is_instance_metadata_name) {
                println!("⚠️ Ignoring {} from the modpack overrides", relative.display());
                return None;
            }
            let dst_path = dst.join(relative);
            if dst_path.exists() && is_player_settings_file(relative) {
                return None; // keep the player's own settings on updates
            }
            if let Some(parent) = dst_path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    return Some(format!("{}: {}", relative.display(), e));
                }
            }
            if std::fs::rename(src_path, &dst_path).is_ok() {
                return None;
            }
            // Refused (or a different volume): copy, then drop the original
            match std::fs::copy(src_path, &dst_path) {
                Ok(_) => {
                    let _ = std::fs::remove_file(src_path);
                    None
                }
                Err(e) => Some(format!("{}: {}", relative.display(), e)),
            }
        })
        .collect();

    if !failures.is_empty() {
        return Err(anyhow::anyhow!(
            "Could not install {} modpack file(s) (antivirus or full disk?): {}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
        ));
    }

    Ok(())
}

#[cfg(test)]
mod move_tests {
    use super::move_dir_contents;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-move-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &std::path::Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn overrides_land_in_the_instance_replacing_old_files_and_keeping_player_settings() {
        let root = temp("ok");
        let (src, dst) = (root.join("overrides"), root.join("instance"));
        write(&src.join("config/a.toml"), "new");
        write(&src.join("scripts/deep/b.zs"), "script");
        write(&src.join("options.txt"), "pack defaults");
        write(&dst.join("config/a.toml"), "old");
        write(&dst.join("options.txt"), "the player's own settings");

        move_dir_contents(&src, &dst).unwrap();

        assert_eq!(std::fs::read_to_string(dst.join("config/a.toml")).unwrap(), "new", "pack files replace old ones");
        assert_eq!(std::fs::read_to_string(dst.join("scripts/deep/b.zs")).unwrap(), "script");
        assert_eq!(std::fs::read_to_string(dst.join("options.txt")).unwrap(), "the player's own settings");
        assert!(!src.join("config/a.toml").exists(), "files are moved, not written twice");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn overrides_cannot_replace_the_instance_record() {
        let root = temp("record");
        let (src, dst) = (root.join("overrides"), root.join("instance"));
        write(&src.join("Instance.JSON"), "planted");
        write(&src.join("config/instance.json"), "a mod's own file");
        write(&dst.join("instance.json"), "ours");

        move_dir_contents(&src, &dst).unwrap();

        assert_eq!(std::fs::read_to_string(dst.join("instance.json")).unwrap(), "ours");
        assert!(dst.join("config/instance.json").exists(), "only the top-level one is reserved");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_source_or_an_unwritable_target_is_reported() {
        let root = temp("err");
        assert!(move_dir_contents(&root.join("nope"), &root.join("dst")).is_err());

        let src = root.join("overrides");
        write(&src.join("config/a.toml"), "x");
        // A *file* named "config" in the instance makes creating config/ impossible
        let dst = root.join("instance");
        write(&dst.join("config"), "blocker");
        let err = move_dir_contents(&src, &dst).unwrap_err().to_string();
        assert!(err.contains("Could not install 1 modpack file(s)"), "{}", err);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Folder inside the instance where an update leaves the files it would otherwise delete
#[cfg(test)]
pub const SET_ASIDE_DIR: &str = "removed-by-update";

/// Full update without a file list from the previous install (instances from 0.1.10 and
/// earlier, or a Reinstall): every mod and resource pack the new manifest does not list
/// is MOVED to `removed-by-update/<date>/` instead of deleted. Without that list the
/// launcher cannot tell an old pack file from one the player added, and deleting them
/// lost players' own mods. Moving them out of `mods/` still avoids duplicate-mod crashes.
/// Returns how many files were set aside.
#[cfg(test)]
pub fn set_aside_unlisted_files(
    instance_dir: &std::path::Path,
    new_expected_files: &std::collections::HashSet<String>,
) -> usize {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let stash = instance_dir.join(SET_ASIDE_DIR).join(stamp);
    let mut moved = 0;
    for (dir, ext) in [("mods", "jar"), ("resourcepacks", "zip")] {
        let Ok(entries) = std::fs::read_dir(instance_dir.join(dir)) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let matches_ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case(ext))
                .unwrap_or(false);
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            if !path.is_file() || !matches_ext || new_expected_files.contains(&format!("{}/{}", dir, name)) {
                continue;
            }
            let target_dir = stash.join(dir);
            if std::fs::create_dir_all(&target_dir).is_ok()
                && std::fs::rename(&path, target_dir.join(name)).is_ok()
            {
                println!("📦 Set aside (not in the new manifest): {}/{}", dir, name);
                moved += 1;
            }
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::{is_player_settings_file, is_safe_relative_path, set_aside_unlisted_files, SET_ASIDE_DIR};
    use std::collections::HashSet;
    use std::path::Path;

    #[test]
    fn manifest_paths_must_stay_inside_the_instance() {
        assert!(is_safe_relative_path("mods/a.jar"));
        assert!(is_safe_relative_path("config/sub/x.toml"));
        assert!(is_safe_relative_path("overrides"));
        assert!(!is_safe_relative_path("../../Startup/x.exe"));
        assert!(!is_safe_relative_path("mods/../../x.jar"));
        assert!(!is_safe_relative_path(".."));
        assert!(!is_safe_relative_path("/etc/passwd"));
        assert!(!is_safe_relative_path("C:\\Users\\x"));
        assert!(!is_safe_relative_path("mods\\..\\x.jar"));
        assert!(!is_safe_relative_path(""));
        assert!(!is_safe_relative_path("mods//a.jar"));
    }

    #[test]
    fn unlisted_mods_are_moved_aside_not_deleted() {
        let dir = std::env::temp_dir().join(format!("lk-setaside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::create_dir_all(dir.join("resourcepacks")).unwrap();
        std::fs::write(dir.join("mods/pack.jar"), b"p").unwrap();
        std::fs::write(dir.join("mods/players-own.jar"), b"o").unwrap();
        std::fs::write(dir.join("resourcepacks/old.zip"), b"r").unwrap();
        let expected: HashSet<String> = ["mods/pack.jar".to_string()].into_iter().collect();

        assert_eq!(set_aside_unlisted_files(&dir, &expected), 2);

        assert!(dir.join("mods/pack.jar").exists());
        assert!(!dir.join("mods/players-own.jar").exists());
        let stash = std::fs::read_dir(dir.join(SET_ASIDE_DIR)).unwrap().next().unwrap().unwrap().path();
        assert!(stash.join("mods/players-own.jar").exists());
        assert!(stash.join("resourcepacks/old.zip").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_top_level_player_settings_are_kept() {
        assert!(is_player_settings_file(Path::new("options.txt")));
        assert!(is_player_settings_file(Path::new("servers.dat")));
        assert!(!is_player_settings_file(Path::new("config/options.txt")));
        assert!(!is_player_settings_file(Path::new("mods/a.jar")));
    }
}
