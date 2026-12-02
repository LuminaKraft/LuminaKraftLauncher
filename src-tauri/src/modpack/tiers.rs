//! Tiers ("gamas") of a modpack: low / medium / high.
//!
//! A modpack stays ONE ZIP. The author puts a `luminakraft-tiers.json` in the root of it
//! listing, per tier, the mods (or resource packs) that tier switches off:
//!
//! ```json
//! { "schema": 1, "default": "medium",
//!   "tiers": { "low":    { "disable": ["mods/shaderthing.jar", "mods/bigmap.jar"] },
//!              "medium": { "disable": ["mods/shaderthing.jar"] },
//!              "high":   { "disable": [] } } }
//! ```
//!
//! The launcher applies a tier by renaming `x.jar` to `x.jar.disabled` (the loaders and the
//! integrity check ignore that), so changing tier is a few renames: no download, no reinstall.
//! This is unrelated to the JVM "performance profiles" in `jvm_flags.rs`.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// Name of the descriptor, in the ZIP root and (copied) in the instance folder
pub const DESCRIPTOR_FILE: &str = "luminakraft-tiers.json";
const SUPPORTED_SCHEMA: u32 = 1;
/// Tier ids the launcher knows, lowest first
pub const TIER_IDS: [&str; 3] = ["low", "medium", "high"];
const MAX_DESCRIPTOR_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TierSpec {
    #[serde(default)]
    pub disable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TierDescriptor {
    pub schema: u32,
    #[serde(default)]
    pub default: Option<String>,
    pub tiers: BTreeMap<String, TierSpec>,
}

/// One tier as shown to the player
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TierInfo {
    pub id: String,
    pub disabled_count: usize,
}

/// A path the descriptor may switch off: a top-level jar in `mods/` or zip in `resourcepacks/`.
/// Anything else (parent folders, absolute paths, nested files) is dropped.
fn sanitize_path(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return None;
    }
    let lower = parts[1].to_ascii_lowercase();
    let ok = match parts[0] {
        "mods" => lower.ends_with(".jar"),
        "resourcepacks" => lower.ends_with(".zip"),
        _ => false,
    };
    ok.then_some(normalized)
}

pub fn parse_descriptor(text: &str) -> Result<TierDescriptor> {
    let mut descriptor: TierDescriptor =
        serde_json::from_str(text).map_err(|e| anyhow!("Invalid {}: {}", DESCRIPTOR_FILE, e))?;
    if descriptor.schema != SUPPORTED_SCHEMA {
        return Err(anyhow!("Unsupported {} schema {}", DESCRIPTOR_FILE, descriptor.schema));
    }
    descriptor.tiers.retain(|id, _| TIER_IDS.contains(&id.as_str()));
    for spec in descriptor.tiers.values_mut() {
        let mut seen = HashSet::new();
        spec.disable = spec
            .disable
            .iter()
            .filter_map(|p| sanitize_path(p))
            .filter(|p| seen.insert(p.clone()))
            .collect();
    }
    if descriptor.tiers.is_empty() {
        return Err(anyhow!("{} has no known tier (low, medium, high)", DESCRIPTOR_FILE));
    }
    Ok(descriptor)
}

/// Descriptor text from the modpack ZIP; `None` when the ZIP has none (a modpack without tiers)
pub fn read_descriptor_text_from_zip(zip_path: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(zip_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name(DESCRIPTOR_FILE).ok()?;
    if entry.size() > MAX_DESCRIPTOR_BYTES {
        return None;
    }
    let mut text = String::new();
    entry.take(MAX_DESCRIPTOR_BYTES).read_to_string(&mut text).ok()?;
    Some(text)
}

pub fn descriptor_path(instance_dir: &Path) -> PathBuf {
    instance_dir.join(DESCRIPTOR_FILE)
}

/// Descriptor stored in the instance; `None` when missing or unreadable
pub fn read_instance_descriptor(instance_dir: &Path) -> Option<TierDescriptor> {
    let text = std::fs::read_to_string(descriptor_path(instance_dir)).ok()?;
    parse_descriptor(&text).ok()
}

impl TierDescriptor {
    /// Tiers in display order (low, medium, high)
    pub fn infos(&self) -> Vec<TierInfo> {
        TIER_IDS
            .iter()
            .filter_map(|id| {
                self.tiers.get(*id).map(|spec| TierInfo {
                    id: (*id).to_string(),
                    disabled_count: spec.disable.len(),
                })
            })
            .collect()
    }

    pub fn has_tier(&self, tier: &str) -> bool {
        self.tiers.contains_key(tier)
    }

    /// The tier to install: the one the instance already has, else the descriptor's
    /// default, else the best available.
    pub fn choose_tier(&self, previous: Option<&str>) -> String {
        if let Some(p) = previous {
            if self.has_tier(p) {
                return p.to_string();
            }
        }
        if let Some(d) = self.default.as_deref() {
            if self.has_tier(d) {
                return d.to_string();
            }
        }
        TIER_IDS
            .iter()
            .rev()
            .find(|id| self.has_tier(id))
            .map(|id| (*id).to_string())
            .unwrap_or_else(|| TIER_IDS[0].to_string())
    }

    /// Files this tier switches off
    pub fn paths_off(&self, tier: &str) -> Vec<String> {
        self.tiers.get(tier).map(|s| s.disable.clone()).unwrap_or_default()
    }

    /// Files any tier can switch off that THIS tier leaves on
    pub fn paths_on(&self, tier: &str) -> Vec<String> {
        let off: HashSet<&String> = self.tiers.get(tier).map(|s| s.disable.iter().collect()).unwrap_or_default();
        let all: BTreeSet<&String> = self.tiers.values().flat_map(|s| s.disable.iter()).collect();
        all.into_iter().filter(|p| !off.contains(*p)).cloned().collect()
    }
}

/// Switch everything the descriptor can switch off back on. Used when a new version of the
/// modpack drops its tiers, so no mod stays parked as `.disabled` with nothing to manage it.
pub fn enable_all(instance_dir: &Path, descriptor: &TierDescriptor) -> Result<()> {
    let all: BTreeSet<&String> = descriptor.tiers.values().flat_map(|s| s.disable.iter()).collect();
    for rel in all {
        let live = instance_dir.join(rel);
        let parked = disabled_name(&live);
        if parked.is_file() {
            if live.is_file() {
                std::fs::remove_file(&parked)?;
            } else {
                std::fs::rename(&parked, &live)?;
            }
        }
    }
    Ok(())
}

fn disabled_name(live: &Path) -> PathBuf {
    let mut name = live.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".disabled");
    live.with_file_name(name)
}

/// Make the instance match `tier`: switch off what it disables, switch back on what any
/// other tier disabled. Idempotent. If a rename fails, the ones already done are undone.
pub fn apply_tier(instance_dir: &Path, descriptor: &TierDescriptor, tier: &str) -> Result<()> {
    if !descriptor.has_tier(tier) {
        return Err(anyhow!("Unknown tier '{}'", tier));
    }
    let off: HashSet<String> = descriptor.paths_off(tier).into_iter().collect();
    let on = descriptor.paths_on(tier);

    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new(); // (from, to)
    let result = (|| -> Result<()> {
        for rel in descriptor.paths_off(tier) {
            let live = instance_dir.join(&rel);
            let parked = disabled_name(&live);
            if live.is_file() {
                // rename replaces a leftover parked copy from an older install in one step,
                // so a failure never leaves us without either file
                std::fs::rename(&live, &parked)?;
                done.push((live, parked));
            }
        }
        for rel in on.iter().filter(|p| !off.contains(*p)) {
            let live = instance_dir.join(rel);
            let parked = disabled_name(&live);
            if parked.is_file() {
                if live.is_file() {
                    std::fs::remove_file(&parked)?; // a fresh copy came with the update
                } else {
                    std::fs::rename(&parked, &live)?;
                    done.push((parked, live));
                }
            }
        }
        Ok(())
    })();

    if let Err(e) = result {
        for (from, to) in done.into_iter().rev() {
            let _ = std::fs::rename(&to, &from);
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("lk-tiers-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("mods")).unwrap();
            std::fs::create_dir_all(dir.join("resourcepacks")).unwrap();
            TempDir(dir)
        }
        fn write(&self, rel: &str) {
            std::fs::write(self.0.join(rel), rel).unwrap();
        }
        fn exists(&self, rel: &str) -> bool {
            self.0.join(rel).exists()
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const JSON: &str = r#"{ "schema": 1, "default": "medium", "tiers": {
        "low":    { "disable": ["mods/shader.jar", "mods/map.jar", "resourcepacks/hd.zip"] },
        "medium": { "disable": ["mods/shader.jar"] },
        "high":   { "disable": [] } } }"#;

    fn descriptor() -> TierDescriptor {
        parse_descriptor(JSON).unwrap()
    }

    #[test]
    fn parses_and_lists_tiers_in_order() {
        let infos = descriptor().infos();
        let ids: Vec<&str> = infos.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["low", "medium", "high"]);
        assert_eq!(infos[0].disabled_count, 3);
    }

    #[test]
    fn rejects_bad_schema_and_empty_tiers() {
        assert!(parse_descriptor(r#"{"schema":2,"tiers":{"low":{}}}"#).is_err());
        assert!(parse_descriptor(r#"{"schema":1,"tiers":{"ultra":{}}}"#).is_err());
        assert!(parse_descriptor("not json").is_err());
    }

    #[test]
    fn unsafe_and_unsupported_paths_are_dropped() {
        let d = parse_descriptor(
            r#"{"schema":1,"tiers":{"low":{"disable":
            ["mods/ok.jar","../evil.jar","mods/../x.jar","/abs/x.jar","mods/sub/x.jar","config/a.jar","mods/readme.txt","mods\\win.jar","mods/ok.jar"]}}}"#,
        )
        .unwrap();
        assert_eq!(d.paths_off("low"), ["mods/ok.jar", "mods/win.jar"]);
    }

    #[test]
    fn choose_tier_keeps_previous_then_default_then_best() {
        let d = descriptor();
        assert_eq!(d.choose_tier(Some("low")), "low");
        assert_eq!(d.choose_tier(Some("gone")), "medium");
        assert_eq!(d.choose_tier(None), "medium");
        let no_default = parse_descriptor(r#"{"schema":1,"tiers":{"low":{},"medium":{}}}"#).unwrap();
        assert_eq!(no_default.choose_tier(None), "medium");
    }

    #[test]
    fn applying_low_disables_and_going_back_to_high_restores() {
        let dir = TempDir::new("switch");
        for f in ["mods/shader.jar", "mods/map.jar", "mods/core.jar", "resourcepacks/hd.zip"] {
            dir.write(f);
        }
        let d = descriptor();

        apply_tier(&dir.0, &d, "low").unwrap();
        assert!(!dir.exists("mods/shader.jar") && dir.exists("mods/shader.jar.disabled"));
        assert!(!dir.exists("mods/map.jar") && dir.exists("mods/map.jar.disabled"));
        assert!(!dir.exists("resourcepacks/hd.zip") && dir.exists("resourcepacks/hd.zip.disabled"));
        assert!(dir.exists("mods/core.jar"), "mods no tier mentions stay untouched");

        apply_tier(&dir.0, &d, "medium").unwrap();
        assert!(dir.exists("mods/map.jar") && !dir.exists("mods/map.jar.disabled"));
        assert!(dir.exists("mods/shader.jar.disabled"));

        apply_tier(&dir.0, &d, "high").unwrap();
        assert!(dir.exists("mods/shader.jar") && dir.exists("resourcepacks/hd.zip"));
        assert!(!dir.exists("mods/shader.jar.disabled"));
    }

    #[test]
    fn applying_twice_changes_nothing() {
        let dir = TempDir::new("idempotent");
        dir.write("mods/shader.jar");
        let d = descriptor();
        apply_tier(&dir.0, &d, "medium").unwrap();
        apply_tier(&dir.0, &d, "medium").unwrap();
        assert!(dir.exists("mods/shader.jar.disabled") && !dir.exists("mods/shader.jar"));
    }

    #[test]
    fn an_update_that_ships_the_mod_again_replaces_the_parked_copy() {
        let dir = TempDir::new("update");
        dir.write("mods/shader.jar.disabled"); // from the previous install
        dir.write("mods/shader.jar"); // the new version of the pack brought it back
        apply_tier(&dir.0, &descriptor(), "medium").unwrap();
        assert!(dir.exists("mods/shader.jar.disabled") && !dir.exists("mods/shader.jar"));
        let kept = std::fs::read_to_string(dir.0.join("mods/shader.jar.disabled")).unwrap();
        assert_eq!(kept, "mods/shader.jar", "the file that was live wins");
    }

    #[test]
    fn a_players_own_mods_and_missing_files_are_left_alone() {
        let dir = TempDir::new("manual");
        dir.write("mods/my-own-mod.jar"); // not in the descriptor
        // shader.jar / map.jar are not installed at all
        apply_tier(&dir.0, &descriptor(), "low").unwrap();
        assert!(dir.exists("mods/my-own-mod.jar"));
        assert!(!dir.exists("mods/shader.jar.disabled"));
    }

    #[test]
    fn enable_all_brings_every_parked_mod_back() {
        let dir = TempDir::new("enable-all");
        dir.write("mods/shader.jar.disabled");
        dir.write("mods/map.jar.disabled");
        dir.write("mods/map.jar"); // a fresh copy already exists: the parked one is stale
        enable_all(&dir.0, &descriptor()).unwrap();
        assert!(dir.exists("mods/shader.jar") && dir.exists("mods/map.jar"));
        assert!(!dir.exists("mods/shader.jar.disabled") && !dir.exists("mods/map.jar.disabled"));
    }

    #[test]
    fn unknown_tier_is_an_error_and_touches_nothing() {
        let dir = TempDir::new("unknown");
        dir.write("mods/shader.jar");
        assert!(apply_tier(&dir.0, &descriptor(), "ultra").is_err());
        assert!(dir.exists("mods/shader.jar"));
    }

    #[test]
    fn paths_on_and_off_split_the_union() {
        let d = descriptor();
        assert_eq!(d.paths_off("medium"), ["mods/shader.jar"]);
        assert_eq!(d.paths_on("medium"), ["mods/map.jar", "resourcepacks/hd.zip"]);
        assert!(d.paths_off("high").is_empty());
    }
}
