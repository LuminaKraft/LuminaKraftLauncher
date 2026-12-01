pub mod curseforge;
pub mod modrinth;
pub mod extraction;
pub mod integrity;
 
pub use extraction::extract_zip;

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

/// Folder inside the instance where an update leaves the files it would otherwise delete
pub const SET_ASIDE_DIR: &str = "removed-by-update";

/// Full update without a file list from the previous install (instances from 0.1.10 and
/// earlier, or a Reinstall): every mod and resource pack the new manifest does not list
/// is MOVED to `removed-by-update/<date>/` instead of deleted. Without that list the
/// launcher cannot tell an old pack file from one the player added, and deleting them
/// lost players' own mods. Moving them out of `mods/` still avoids duplicate-mod crashes.
/// Returns how many files were set aside.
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
