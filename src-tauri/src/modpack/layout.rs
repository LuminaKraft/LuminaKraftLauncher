//! Checks on a package's structure before anything is planned from it. A layout the
//! installer cannot read yields an empty file list, and an update treats every file missing
//! from that list as retired by the author.

use anyhow::{bail, Result};
use std::path::Path;

/// Top folders of a Minecraft instance: any other folder around them is a wrapper
const INSTANCE_DIRS: &[&str] = &[
    "mods", "config", "defaultconfigs", "resourcepacks", "shaderpacks", "kubejs", "scripts",
    "saves", "data", "local",
];
/// Folders whose presence means the ZIP carries pack content
const CONTENT_DIRS: &[&str] = &[
    "mods", "config", "defaultconfigs", "resourcepacks", "shaderpacks", "kubejs", "scripts",
];

/// The overrides folder a CurseForge `manifest.json` declares (`overrides` when it says nothing)
pub fn declared_overrides(manifest: &str) -> String {
    serde_json::from_str::<serde_json::Value>(manifest)
        .ok()
        .and_then(|value| value.get("overrides")?.as_str().map(str::to_owned))
        .filter(|folder| super::is_safe_relative_path(folder))
        .map(|folder| folder.replace('\\', "/"))
        .unwrap_or_else(|| "overrides".to_owned())
}

/// The folders under `root` that are `folder` in any letter case, the exact spelling last so
/// that its files win. Windows and macOS find `Overrides/` when asked for `overrides/`; Linux
/// does not, and one package must install the same everywhere.
pub fn matching_folders(root: &Path, folder: &str) -> Vec<std::path::PathBuf> {
    let mut found = vec![root.to_path_buf()];
    for part in folder.split(['/', '\\']) {
        found = found
            .iter()
            .flat_map(|dir| {
                let mut matches: Vec<_> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.eq_ignore_ascii_case(part)))
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect();
                matches.sort_by_key(|path| path.file_name().is_some_and(|name| name == part));
                matches
            })
            .collect();
    }
    found
}

/// `path` with a known top folder in the spelling the game reads (`Mods/A.jar` -> `mods/A.jar`).
/// Only that first folder: names below it belong to the author and the mods that read them.
pub fn canonical_top(path: &str) -> String {
    match path.split_once('/') {
        Some((top, rest)) if is_one_of(top, CONTENT_DIRS) => format!("{}/{rest}", top.to_ascii_lowercase()),
        _ => path.to_owned(),
    }
}

/// `canonical_top` applied to an extracted folder that mirrors an instance. Never replaces a
/// file: where two spellings are separate folders they are merged, and a clash is an error.
pub fn canonicalize_top_folders(root: &Path) -> Result<()> {
    let names: Vec<_> = std::fs::read_dir(root)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<std::io::Result<_>>()?;
    for name in &names {
        let Some(name) = name.to_str() else { continue };
        let lower = name.to_ascii_lowercase();
        if name == lower || !is_one_of(name, CONTENT_DIRS) || !root.join(name).is_dir() {
            continue;
        }
        let (from, to) = (root.join(name), root.join(&lower));
        if !names.iter().any(|other| other == lower.as_str()) {
            std::fs::rename(from, to)?;
            continue;
        }
        for entry in walkdir::WalkDir::new(&from) {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let target = to.join(entry.path().strip_prefix(&from)?);
            if target.symlink_metadata().is_ok() {
                bail!("INVALID_MODPACK: \"{name}\" and \"{lower}\" hold the same file {}", target.display());
            }
            std::fs::create_dir_all(target.parent().unwrap_or(&to))?;
            std::fs::rename(entry.path(), target)?;
        }
        std::fs::remove_dir_all(from)?;
    }
    Ok(())
}

/// Two entries of one instance folder that would be installed as the same file
fn check_collisions(files: &[String], folder: Option<&str>) -> Result<()> {
    let mut seen = std::collections::HashMap::new();
    for file in files {
        let relative = match folder {
            Some(folder) if is_inside(file, folder) => &file[folder.len() + 1..],
            Some(_) => continue,
            None => file.as_str(),
        };
        if let Some(other) = seen.insert(canonical_top(relative), file) {
            bail!("INVALID_MODPACK: {other} and {file} would be the same file");
        }
    }
    Ok(())
}

/// `format` is what `detect_modrinth` returned: Modrinth, CurseForge or a plain ZIP
pub fn check_package_layout(zip_path: &Path, format: Option<bool>) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path)?)?;
    let files: Vec<String> = archive
        .file_names()
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .map(|name| name.replace('\\', "/").trim_start_matches("./").to_owned())
        .filter(|name| !name.ends_with('/') && !name.starts_with("__MACOSX/") && !name.ends_with(".DS_Store"))
        .collect();

    match format {
        None => {
            check_collisions(&files, None)?;
            check_plain(&files)
        }
        Some(true) => {
            let folders = ["overrides".to_owned(), "client-overrides".to_owned()];
            for folder in &folders {
                check_collisions(&files, Some(folder))?;
            }
            check_manifest_pack(&files, &folders)
        }
        Some(false) => {
            use std::io::Read;
            let mut manifest = String::new();
            archive.by_name("manifest.json")?.take(super::MAX_MANIFEST_BYTES).read_to_string(&mut manifest)?;
            let folder = declared_overrides(&manifest);
            check_collisions(&files, Some(&folder))?;
            check_manifest_pack(&files, &[folder])
        }
    }
}

fn is_one_of(part: &str, names: &[&str]) -> bool {
    names.iter().any(|name| part.eq_ignore_ascii_case(name))
}

fn is_jar(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".jar")
}

/// Whether `path` is under `folder`, in any letter case (see `matching_folders`)
pub fn is_inside(path: &str, folder: &str) -> bool {
    let prefix = format!("{folder}/");
    path.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(&prefix))
}

fn check_plain(files: &[String]) -> Result<()> {
    let has_root_mods = files.iter().any(|file| is_inside(file, "mods") && is_jar(file));
    // Next to a mods/ folder a loose JAR is an extra (an installer); alone, it is the mods
    if let Some(jar) = files.iter().find(|file| !has_root_mods && !file.contains('/') && is_jar(file)) {
        bail!("INVALID_MODPACK: {jar} is at the root of the ZIP; mods must be inside mods/");
    }
    let first = files.first().and_then(|file| file.split_once('/')).map(|(top, _)| top);
    let single_folder = first.filter(|top| files.iter().all(|file| file.split_once('/').is_some_and(|(t, _)| t == *top)));

    for file in files {
        let parts: Vec<&str> = file.split('/').collect();
        if parts.len() < 2 || is_one_of(parts[0], INSTANCE_DIRS) {
            continue;
        }
        let is_manifest = is_one_of(parts[1], &["manifest.json", "modrinth.index.json"]);
        let wrapped_content = single_folder == Some(parts[0]) && (is_manifest || is_one_of(parts[1], CONTENT_DIRS));
        let wrapped_mods = !has_root_mods
            && ((parts.len() == 2 && (is_jar(file) || is_manifest))
                || (parts.len() > 2 && is_one_of(parts[1], &["mods"]) && is_jar(file)));
        if wrapped_content || wrapped_mods {
            bail!("INVALID_MODPACK: the pack is wrapped in the folder \"{}\" ({file}); zip its contents, not the folder", parts[0]);
        }
    }
    Ok(())
}

fn check_manifest_pack(files: &[String], overrides: &[String]) -> Result<()> {
    let outside: Vec<&String> = files
        .iter()
        .filter(|file| {
            !overrides.iter().any(|folder| is_inside(file, folder)) && !is_inside(file, "server-overrides")
        })
        .collect();
    let has_overrides = files.iter().any(|file| overrides.iter().any(|folder| is_inside(file, folder)));

    for file in outside {
        let mut parents: Vec<&str> = file.split('/').collect();
        parents.pop();
        let stray_mod = is_jar(file) && parents.iter().any(|part| part.eq_ignore_ascii_case("mods"));
        let lost_content = !has_overrides && parents.iter().any(|part| is_one_of(part, CONTENT_DIRS));
        if stray_mod || lost_content {
            bail!(
                "INVALID_MODPACK: {file} is outside the overrides folder \"{}\" and would not be installed",
                overrides[0]
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(files: &[&str]) -> bool {
        check_plain(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>()).is_ok()
    }
    fn manifest(files: &[&str], folder: &str) -> bool {
        check_manifest_pack(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>(), &[folder.into()]).is_ok()
    }

    #[test]
    fn accepts_the_layouts_in_use() {
        assert!(plain(&["mods/a.jar", "config/a.toml", "options.txt", "minecraftinstance.json", "lkpiece_mapa/region/x.dat"]));
        assert!(plain(&["config/a.toml"]));
        assert!(plain(&["mods/a.jar", "forge-installer.jar"]));
        assert!(plain(&["options.txt", "servers.dat"]));
        assert!(plain(&["mods/a.jar", "extra/readme.txt"]));
        assert!(manifest(&["manifest.json", "modlist.html"], "overrides"));
        assert!(manifest(&["manifest.json", "overrides/mods/a.jar", "luminakraft-tiers.json"], "overrides"));
        assert!(manifest(&["manifest.json", "custom/mods/a.jar", "server-overrides/mods/s.jar"], "custom"));
        assert!(manifest(&["manifest.json", "overrides/config/a.toml"], "overrides"));
    }

    #[test]
    fn refuses_layouts_that_would_install_without_the_mods() {
        assert!(!plain(&["Pack/mods/a.jar", "Pack/config/a.toml"]));
        assert!(!plain(&["Pack/config/a.toml"]));
        assert!(!plain(&["Pack/mods/a.jar", "readme.txt"]));
        assert!(!plain(&["MisMods/a.jar", "MisMods/b.jar"]));
        assert!(!plain(&["a.jar", "b.jar"]));
        assert!(!plain(&["Pack/manifest.json", "Pack/overrides/mods/a.jar"]));
        assert!(!plain(&["overrides/mods/a.jar"]));
        assert!(!manifest(&["manifest.json", "mods/a.jar"], "overrides"));
        assert!(!manifest(&["manifest.json", "overrides/mods/a.jar"], "custom"));
        assert!(!manifest(&["manifest.json", "overrides/mods/a.jar", "custom/config/x"], "custom"));
        assert!(!manifest(&["manifest.json", "overrides/config/a.toml"], "custom"));
        assert!(!manifest(&["manifest.json", "overrides/config/a.toml", "mods/a.jar"], "overrides"));
    }

    /// What the installer would do with a package, up to its first download
    fn installs(zip: &std::path::PathBuf, dir: &std::path::PathBuf) -> Result<()> {
        let format = crate::modpack::detect_modrinth(zip)?;
        check_package_layout(zip, format)?;
        crate::modpack::extract_zip(zip, dir)?;
        match format {
            Some(false) => {
                use crate::modpack::curseforge::manifest::{get_modloader_info, read_manifest};
                get_modloader_info(&read_manifest(dir)?)?;
            }
            Some(true) => {
                use crate::modpack::modrinth::manifest::{get_minecraft_version, get_modloader_info, read_manifest};
                let manifest = read_manifest(dir)?;
                get_modloader_info(&manifest)?;
                get_minecraft_version(&manifest)?;
            }
            None => {}
        }
        Ok(())
    }

    /// The same cases run against the publisher's checks in `publishPackage.test.tsx`
    #[test]
    fn agrees_with_the_publisher_on_the_shared_cases() {
        use std::io::Write;
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/package-cases.json")).unwrap();
        let mut wrong = Vec::new();
        for case in &cases {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("pack.zip");
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (name, content) in case["files"].as_object().unwrap() {
                zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(content.as_str().unwrap().as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            let result = installs(&path, &temp.path().join("out"));
            if result.is_ok() != case["ok"].as_bool().unwrap() {
                wrong.push(format!("{}: {:?}", case["name"], result.err()));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn finds_the_overrides_folder_in_any_letter_case() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("Custom/Files")).unwrap();
        std::fs::write(temp.path().join("overrides"), "a file, not a folder").unwrap();
        // The name as it is on disk, which is what a case-sensitive file system needs
        let found = matching_folders(temp.path(), "custom/files");
        assert_eq!(found, [temp.path().join("Custom").join("Files")]);
        assert!(matching_folders(temp.path(), "overrides").is_empty());
        assert!(matching_folders(temp.path(), "missing").is_empty());
    }

    #[test]
    fn reads_the_declared_folder() {
        assert_eq!(declared_overrides(r#"{"overrides":"custom"}"#), "custom");
        assert_eq!(declared_overrides(r#"{"overrides":"../x"}"#), "overrides");
        assert_eq!(declared_overrides("{}"), "overrides");
    }
}
