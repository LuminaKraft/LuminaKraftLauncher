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

use anyhow::{anyhow, Context, Result};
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
    if !super::is_plain_file_name(parts[1]) {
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

/// Detached proof for the originals parked by this instance. Legacy names remain separate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierParkedProof {
    hashes: BTreeMap<String, String>,
    signature: String,
}

impl TierParkedProof {
    fn signed_payload(instance: &str, hashes: &BTreeMap<String, String>) -> Result<String> {
        anyhow::ensure!(!hashes.is_empty(), "Missing tier proof hashes");
        for (path, hash) in hashes {
            anyhow::ensure!(
                sanitize_path(path).as_deref() == Some(path.as_str())
                    && hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "Invalid tier proof entry"
            );
        }
        let payload = serde_json::to_vec(&("luminakraft.tierParkedProof.v1", instance, hashes))?;
        super::integrity::sign_integrity_payload(&payload)
    }

    fn is_valid(&self, instance: &str) -> bool {
        Self::signed_payload(instance, &self.hashes).is_ok_and(|expected| self.signature == expected)
    }

    /// The field is optional. Malformed or unverified proof is treated as absent,
    /// so old or damaged metadata can still be read without trusting parked files.
    pub(crate) fn verify_for_instance(proof: Option<Self>, instance: &str) -> Option<Self> {
        proof.filter(|proof| proof.is_valid(instance))
    }
}

pub(crate) fn deserialize_parked_proof<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<TierParkedProof>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(raw).ok())
}

fn path_metadata(path: &Path) -> Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn is_link(metadata: &std::fs::Metadata) -> bool {
    if metadata.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    false
}

fn has_verified_bytes(
    path: &PathBuf,
    metadata: &std::fs::Metadata,
    reference: Option<&String>,
) -> Result<bool> {
    let Some(reference) = reference else { return Ok(false) };
    Ok(metadata.is_file() && !is_link(metadata)
        && super::integrity::hash_file(path)?.eq_ignore_ascii_case(reference))
}

struct TierMove {
    from: PathBuf,
    to: PathBuf,
    relative: String,
    hash: String,
}

pub(crate) struct ManualTierPlan {
    moves: Vec<TierMove>,
    pub parked: Vec<String>,
    pub enabled: Vec<(String, String)>,
}

impl ManualTierPlan {
    pub fn stage(&self, stage: &mut crate::utils::install_stage::InstallStage, instance: &Path) -> Result<()> {
        for TierMove { from, to, relative, hash } in &self.moves {
            stage.stage_verified_move(from.strip_prefix(instance)?, to.strip_prefix(instance)?, hash)
                .with_context(|| format!("INSTALL_FILE_CONFLICT: {}",
                    serde_json::to_string(&[relative]).unwrap_or_else(|_| "[]".into())))?;
        }
        Ok(())
    }

    pub fn update_proof(&self, previous: Option<TierParkedProof>, id: &str) -> Result<Option<TierParkedProof>> {
        let mut hashes = previous.map(|proof| proof.hashes).unwrap_or_default();
        for (relative, _) in &self.enabled {
            hashes.remove(relative);
        }
        for item in &self.moves {
            if self.parked.contains(&item.relative) {
                hashes.insert(item.relative.clone(), item.hash.clone());
            }
        }
        if hashes.is_empty() {
            return Ok(None);
        }
        let signature = TierParkedProof::signed_payload(id, &hashes)?;
        Ok(Some(TierParkedProof { hashes, signature }))
    }
}

/// Preflight the exact paths a manual tier switch would rename or remove.
pub(crate) fn check_manual_switch(
    instance_dir: &Path,
    descriptor: &TierDescriptor,
    tier: &str,
    integrity: Option<&super::integrity::IntegrityData>,
    proof: Option<&TierParkedProof>,
) -> Result<ManualTierPlan> {
    let hashes = integrity
        .filter(|data| super::integrity::verify_signature(&data.file_hashes, &data.signature))
        .map(|data| &data.file_hashes);
    let mut conflicts = BTreeSet::new();
    let mut plan = ManualTierPlan { moves: Vec::new(), parked: Vec::new(), enabled: Vec::new() };
    for (paths, disabling) in [(descriptor.paths_off(tier), true), (descriptor.paths_on(tier), false)] {
        for relative in paths {
            let active = instance_dir.join(&relative);
            let parked = disabled_name(&active);
            let Some(parent) = active.parent() else { continue };
            if path_metadata(parent)?.is_some_and(|metadata| !metadata.is_dir() || is_link(&metadata)) {
                conflicts.insert(relative);
                continue;
            }

            let (source, destination) = if disabling { (&active, &parked) } else { (&parked, &active) };
            let Some(source_metadata) = path_metadata(source)? else { continue };
            let parked_relative = format!("{relative}.disabled");
            let (source_relative, destination_relative) = if disabling {
                (relative.as_str(), parked_relative.as_str())
            } else {
                (parked_relative.as_str(), relative.as_str())
            };

            // A legacy marker supplies a name only. Read a reference solely from a verified signature.
            if path_metadata(destination)?.is_some() {
                conflicts.insert(destination_relative.to_owned());
            }
            let expected = if disabling {
                hashes.and_then(|hashes| hashes.get(source_relative))
            } else {
                proof.and_then(|proof| proof.hashes.get(&relative))
                    .or_else(|| hashes.and_then(|hashes| hashes.get(source_relative)))
            };
            if let Some(hash) = expected {
                if has_verified_bytes(source, &source_metadata, Some(hash))? {
                    plan.moves.push(TierMove {
                        from: source.to_path_buf(),
                        to: destination.to_path_buf(),
                        relative: source_relative.to_owned(),
                        hash: hash.clone(),
                    });
                    if disabling {
                        plan.parked.push(relative);
                    } else {
                        plan.enabled.push((relative, hash.clone()));
                    }
                    continue;
                }
            }
            conflicts.insert(source_relative.to_owned());
        }
    }
    if !conflicts.is_empty() {
        return Err(anyhow!("INSTALL_FILE_CONFLICT: {}", serde_json::to_string(&conflicts)?));
    }
    Ok(plan)
}

#[derive(Default)]
pub(crate) struct InstalledTier {
    pub tier: Option<String>,
    pub parked: Option<Vec<String>>,
    pub proof: Option<TierParkedProof>,
}

pub(crate) fn plan_embedded_tier(
    stage: &mut crate::utils::install_stage::InstallStage,
    text: Option<&str>,
    previous: Option<&crate::InstanceMetadata>,
    previous_hashes: &mut std::collections::HashMap<String, String>,
    managed: &mut HashSet<String>,
    id: &str,
) -> Result<InstalledTier> {
    let descriptor = text.map(parse_descriptor).transpose()?;
    let tier = descriptor.as_ref().map(|descriptor| descriptor.choose_tier(previous.and_then(|m| m.tier.as_deref())));
    let off: BTreeSet<_> = descriptor.as_ref().zip(tier.as_deref())
        .map(|(descriptor, tier)| descriptor.paths_off(tier).into_iter().collect())
        .unwrap_or_default();
    let before = previous.and_then(|item| item.tier_parked.as_deref()).unwrap_or_default();
    let mut proofs = TierParkedProof::verify_for_instance(
        previous.and_then(|item| item.tier_parked_proof.clone()), id,
    ).map(|proof| proof.hashes).unwrap_or_default();
    let mut parked = BTreeSet::new();
    let paths: BTreeSet<_> = before.iter().filter_map(|path| sanitize_path(path)).chain(off.iter().cloned()).collect();
    for relative in paths {
        let active = Path::new(&relative);
        let parked_key = format!("{relative}.disabled");
        let parked_path = Path::new(&parked_key);
        let incoming = stage.tree.join(active);
        let staged_parked = stage.tree.join(parked_path);
        let old = stage.source_hash(parked_path)?;
        let staged_hash = if incoming.is_file() {
            Some(super::integrity::hash_file(&incoming)?)
        } else {
            None
        };
        let matching_proof = old.as_ref().zip(proofs.get(&relative))
            .is_some_and(|(actual, expected)| actual.eq_ignore_ascii_case(expected));
        if off.contains(&relative) {
            if let Some(new_hash) = staged_hash {
                anyhow::ensure!(!staged_parked.exists(), "INSTALL_FILE_CONFLICT: {}",
                    serde_json::to_string(&[&parked_key])?);
                if old.as_deref() == Some(new_hash.as_str()) {
                    std::fs::remove_file(incoming)?;
                } else {
                    anyhow::ensure!(old.is_none() || matching_proof, "INSTALL_FILE_CONFLICT: {}",
                        serde_json::to_string(&[&parked_key])?);
                    std::fs::rename(incoming, staged_parked)?;
                }
                if let Some(current) = stage.source_hash(active)? {
                    anyhow::ensure!(previous_hashes.get(&relative) == Some(&current),
                        "INSTALL_FILE_CONFLICT: {}", serde_json::to_string(&[&relative])?);
                    stage.plan_removal(active)?;
                }
                if matching_proof {
                    previous_hashes.insert(parked_key.clone(), old.clone().unwrap());
                }
                stage.move_requirement(active, parked_path.to_owned());
                managed.remove(&relative);
                managed.insert(parked_key);
                proofs.insert(relative.clone(), new_hash);
                parked.insert(relative);
            } else if old.is_some() {
                managed.insert(parked_key);
                parked.insert(relative);
            }
        } else if before.contains(&relative) && old.is_some() {
            anyhow::ensure!(matching_proof, "INSTALL_FILE_CONFLICT: {}", serde_json::to_string(&[&parked_key])?);
            if staged_hash.is_some() {
                stage.plan_removal(parked_path)?;
            } else {
                stage.stage_verified_move(parked_path, active, old.as_deref().unwrap())?;
                managed.insert(relative.clone());
            }
            proofs.remove(&relative);
        }
    }
    proofs.retain(|relative, _| parked.contains(relative));
    let proof = if proofs.is_empty() {
        None
    } else {
        Some(TierParkedProof { signature: TierParkedProof::signed_payload(id, &proofs)?, hashes: proofs })
    };
    let descriptor_path = Path::new(DESCRIPTOR_FILE);
    if let Some(text) = text {
        if let Some(hash) = stage.source_hash(descriptor_path)? {
            previous_hashes.insert(DESCRIPTOR_FILE.into(), hash);
        }
        std::fs::write(stage.tree.join(descriptor_path), text)?;
    } else {
        stage.plan_removal(descriptor_path)?;
    }
    Ok(InstalledTier { tier, parked: descriptor.map(|_| parked.into_iter().collect()), proof })
}

/// Switch back on the mods the launcher itself parked (the `tier_parked` marker of
/// instance.json). Used when a new version of the modpack drops its tiers, so no mod stays
/// parked as `.disabled` with nothing to manage it. A `.disabled` the player made by hand is
/// not in the marker and is never touched.
#[cfg(test)]
pub fn enable_marked(instance_dir: &Path, marked: &[String]) -> Result<()> {
    for rel in marked.iter().filter_map(|p| sanitize_path(p)) {
        let live = instance_dir.join(&rel);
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

/// Delete the `.disabled` files the launcher parked (they are in `marked`) whose mod no tier
/// manages any more, e.g. the new pack version removed it. Returns the marker entries that
/// are still managed. Best effort: a failed delete is logged and never fails an install.
/// A `.disabled` that is not in `marked` is never looked at.
#[cfg(test)]
pub fn remove_orphans(instance_dir: &Path, descriptor: &TierDescriptor, marked: &[String]) -> Vec<String> {
    let managed: BTreeSet<&String> = descriptor.tiers.values().flat_map(|s| s.disable.iter()).collect();
    let mut kept = Vec::new();
    for rel in marked.iter().filter_map(|p| sanitize_path(p)) {
        if managed.contains(&rel) {
            kept.push(rel);
            continue;
        }
        let parked = disabled_name(&instance_dir.join(&rel));
        if parked.is_file() {
            if let Err(e) = std::fs::remove_file(&parked) {
                eprintln!("⚠️ Could not remove orphaned {}: {}", parked.display(), e);
            }
        }
    }
    kept
}

/// The `tier_parked` marker after applying `tier`: what was already marked plus what was
/// parked now, minus anything this tier leaves on (it was switched back on).
pub fn next_marker(descriptor: &TierDescriptor, tier: &str, kept: &[String], parked_now: &[String]) -> Vec<String> {
    let off: BTreeSet<String> = descriptor.paths_off(tier).into_iter().collect();
    kept.iter()
        .chain(parked_now)
        .filter(|p| off.contains(*p))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Make the instance match `tier`: switch off what it disables, switch back on what any
/// other tier disabled. Idempotent. If a rename fails, the ones already done are undone.
/// Returns the paths (relative, live name) the launcher parked in this call.
#[cfg(test)]
pub fn apply_tier(instance_dir: &Path, descriptor: &TierDescriptor, tier: &str) -> Result<Vec<String>> {
    if !descriptor.has_tier(tier) {
        return Err(anyhow!("Unknown tier '{}'", tier));
    }
    let off: HashSet<String> = descriptor.paths_off(tier).into_iter().collect();
    let on = descriptor.paths_on(tier);

    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new(); // (from, to)
    let mut parked_now: Vec<String> = Vec::new();
    let result = (|| -> Result<()> {
        for rel in descriptor.paths_off(tier) {
            let live = instance_dir.join(&rel);
            let parked = disabled_name(&live);
            if live.is_file() {
                // rename replaces a leftover parked copy from an older install in one step,
                // so a failure never leaves us without either file
                std::fs::rename(&live, &parked)?;
                done.push((live, parked));
                parked_now.push(rel);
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
    Ok(parked_now)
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
    fn a_valid_proof_round_trips_and_is_bound_to_the_instance_and_the_path() {
        let hashes = BTreeMap::from([("mods/shader.jar".to_owned(), "c".repeat(64))]);
        let signature = TierParkedProof::signed_payload("instance-a", &hashes).unwrap();
        let proof = TierParkedProof { hashes, signature };
        let persisted = serde_json::to_string(&proof).unwrap();
        let read: TierParkedProof = serde_json::from_str(&persisted).unwrap();
        assert!(TierParkedProof::verify_for_instance(Some(read), "instance-a").is_some());
        assert!(TierParkedProof::verify_for_instance(Some(proof.clone()), "instance-b").is_none());

        let mut moved = proof.clone();
        let hash = moved.hashes.remove("mods/shader.jar").unwrap();
        moved.hashes.insert("mods/other.jar".into(), hash);
        assert!(TierParkedProof::verify_for_instance(Some(moved), "instance-a").is_none());

        let mut changed = proof;
        changed.hashes.insert("mods/shader.jar".into(), "d".repeat(64));
        assert!(TierParkedProof::verify_for_instance(Some(changed), "instance-a").is_none());
    }

    #[test]
    fn invalid_proof_entries_cannot_attest_an_old_parked_file() {
        for (path, hash) in [
            ("../mods/shader.jar", "a".repeat(64)),
            ("mods/shader.jar.disabled", "a".repeat(64)),
            ("mods/shader.jar", "not-a-sha256".into()),
        ] {
            let hashes = BTreeMap::from([(path.to_owned(), hash)]);
            assert!(TierParkedProof::signed_payload("instance", &hashes).is_err());
        }
        let hashes = BTreeMap::from([("mods/shader.jar".to_owned(), "d".repeat(64))]);
        let legacy = std::collections::HashMap::from_iter(hashes.clone());
        let signature = super::super::integrity::sign_hashes(&legacy).unwrap();
        let unscoped = TierParkedProof { hashes, signature };
        assert!(TierParkedProof::verify_for_instance(Some(unscoped), "instance").is_none());
        assert!(TierParkedProof::verify_for_instance(None, "instance").is_none());
    }

    #[test]
    fn legacy_parked_file_is_kept_and_only_a_switch_that_touches_it_is_refused() {
        let dir = TempDir::new("legacy-manual");
        let parked = "mods/shader.jar.disabled";
        dir.write(parked);
        let desc = descriptor();

        check_manual_switch(&dir.0, &desc, "medium", None, None).unwrap();
        let error = check_manual_switch(&dir.0, &desc, "high", None, None).err().unwrap();

        assert_eq!(error.to_string(), "INSTALL_FILE_CONFLICT: [\"mods/shader.jar.disabled\"]");
        assert_eq!(std::fs::read_to_string(dir.0.join(parked)).unwrap(), parked);
        assert!(!dir.exists("mods/shader.jar"));
    }

    #[test]
    fn a_valid_signed_reference_allows_a_matching_file_but_not_modified_bytes() {
        use super::super::integrity::{hash_file, sign_hashes, IntegrityData};
        let dir = TempDir::new("signed-manual");
        let parked = "mods/shader.jar.disabled";
        let path = dir.0.join(parked);
        dir.write(parked);
        let mut data = IntegrityData::default();
        data.file_hashes.insert(parked.to_owned(), hash_file(&path).unwrap());
        data.signature = sign_hashes(&data.file_hashes).unwrap();

        check_manual_switch(&dir.0, &descriptor(), "high", Some(&data), None).unwrap();

        std::fs::write(&path, "local edit").unwrap();
        let error = check_manual_switch(&dir.0, &descriptor(), "high", Some(&data), None).err().unwrap();
        assert!(error.to_string().contains(parked));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "local edit");
    }

    #[test]
    fn a_destination_collision_preserves_the_players_parked_file() {
        use super::super::integrity::{hash_file, sign_hashes, IntegrityData};
        let dir = TempDir::new("occupied-park");
        let active = "mods/shader.jar";
        let parked = "mods/shader.jar.disabled";
        dir.write(active);
        dir.write(parked);
        let mut data = IntegrityData::default();
        data.file_hashes.insert(active.to_owned(), hash_file(&dir.0.join(active)).unwrap());
        data.signature = sign_hashes(&data.file_hashes).unwrap();

        let error = check_manual_switch(&dir.0, &descriptor(), "medium", Some(&data), None).err().unwrap();

        assert_eq!(error.to_string(), "INSTALL_FILE_CONFLICT: [\"mods/shader.jar.disabled\"]");
        assert_eq!(std::fs::read_to_string(dir.0.join(active)).unwrap(), active);
        assert_eq!(std::fs::read_to_string(dir.0.join(parked)).unwrap(), parked);
    }

    #[test]
    fn rejecting_publication_restores_files_and_the_previous_tier_metadata() {
        use super::super::integrity::{hash_file, sign_hashes, IntegrityData};
        use crate::{filesystem, utils::install_stage::InstallStage};
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("instances/fixture");
        std::fs::create_dir_all(live.join("mods")).unwrap();
        let active = "mods/shader.jar";
        let parked = "mods/shader.jar.disabled";
        std::fs::write(live.join(active), b"original").unwrap();
        std::fs::write(live.join("mods/unrelated.jar.disabled"), b"personal").unwrap();
        let mut data = IntegrityData::default();
        data.file_hashes.insert(active.to_owned(), hash_file(&live.join(active)).unwrap());
        data.signature = sign_hashes(&data.file_hashes).unwrap();
        let mut metadata = filesystem::create_instance_metadata(
            "fixture".into(), "Fixture".into(), "1".into(), "fabric".into(), "1".into(), "1.21".into(),
        );
        metadata.tier = Some("high".into());
        let previous = serde_json::to_vec(&metadata).unwrap();
        std::fs::write(live.join("instance.json"), &previous).unwrap();
        let mut stage = InstallStage::for_instance(&root.path().join("temp"), live.clone(), "fixture").unwrap();

        let plan = check_manual_switch(&live, &descriptor(), "medium", Some(&data), None).unwrap();
        plan.stage(&mut stage, &live).unwrap();
        metadata.tier = Some("medium".into());
        metadata.tier_parked_proof = plan.update_proof(None, "fixture").unwrap();
        assert!(TierParkedProof::verify_for_instance(metadata.tier_parked_proof.clone(), "fixture").is_some());
        stage.stage_metadata(Some(&previous), &metadata).unwrap();
        stage.publish_validated(|_| Err(anyhow!("validation fixture"))).unwrap_err();

        assert_eq!(std::fs::read(live.join(active)).unwrap(), b"original");
        assert!(!live.join(parked).exists());
        assert_eq!(std::fs::read(live.join("instance.json")).unwrap(), previous);
        assert!(live.join("mods/unrelated.jar.disabled").exists());
    }

    #[test]
    fn published_original_proof_survives_reopen_and_allows_verified_reactivation() {
        use super::super::integrity::{hash_file, sign_hashes, sync_tier_hashes, IntegrityData};
        use crate::{filesystem, utils::install_stage::InstallStage};
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("instances/fixture");
        std::fs::create_dir_all(live.join("mods")).unwrap();
        let active = "mods/shader.jar";
        let parked = "mods/shader.jar.disabled";
        std::fs::write(live.join(active), b"original").unwrap();
        let mut data = IntegrityData::default();
        let original = hash_file(&live.join(active)).unwrap();
        data.file_hashes.insert(active.to_owned(), original.clone());
        data.signature = sign_hashes(&data.file_hashes).unwrap();
        let mut initial = filesystem::create_instance_metadata(
            "fixture".into(), "Fixture".into(), "1".into(), "fabric".into(), "1".into(), "1.21".into(),
        );
        initial.integrity = Some(data);
        initial.tier = Some("high".into());
        let metadata_path = live.join("instance.json");
        std::fs::write(&metadata_path, serde_json::to_vec(&initial).unwrap()).unwrap();
        for target in ["medium", "high"] {
            let previous = std::fs::read(&metadata_path).unwrap();
            let mut metadata: crate::InstanceMetadata = serde_json::from_slice(&previous).unwrap();
            let proof = TierParkedProof::verify_for_instance(metadata.tier_parked_proof.take(), "fixture");
            let plan = check_manual_switch(&live, &descriptor(), target, metadata.integrity.as_ref(), proof.as_ref()).unwrap();
            let mut stage = InstallStage::for_instance(&root.path().join("temp"), live.clone(), "fixture").unwrap();
            plan.stage(&mut stage, &live).unwrap();
            sync_tier_hashes(metadata.integrity.as_mut().unwrap(), &plan.parked, &plan.enabled).unwrap();
            metadata.tier_parked_proof = plan.update_proof(proof, "fixture").unwrap();
            metadata.tier = Some(target.to_owned());
            stage.stage_metadata(Some(&previous), &metadata).unwrap();
            stage.publish().unwrap();
            if target == "medium" {
                assert_eq!(metadata.tier_parked_proof.unwrap().hashes[active], original);
                assert!(live.join(parked).exists());
            } else {
                assert!(metadata.tier_parked_proof.is_none());
                assert_eq!(std::fs::read(live.join(active)).unwrap(), b"original");
                assert!(!live.join(parked).exists());
            }
        }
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
    fn enable_marked_brings_back_only_the_marked_mods() {
        let dir = TempDir::new("enable-marked");
        dir.write("mods/shader.jar.disabled");
        dir.write("mods/map.jar.disabled");
        dir.write("mods/map.jar"); // a fresh copy already exists: the parked one is stale
        dir.write("resourcepacks/hd.zip.disabled"); // the player's own, not marked
        let marked = ["mods/shader.jar".to_string(), "mods/map.jar".to_string(), "../evil.jar".to_string()];
        enable_marked(&dir.0, &marked).unwrap();
        assert!(dir.exists("mods/shader.jar") && dir.exists("mods/map.jar"));
        assert!(!dir.exists("mods/shader.jar.disabled") && !dir.exists("mods/map.jar.disabled"));
        assert!(dir.exists("resourcepacks/hd.zip.disabled"), "unmarked .disabled is left alone");
    }

    #[test]
    fn marker_fills_on_low_and_empties_on_high() {
        let dir = TempDir::new("marker");
        for f in ["mods/shader.jar", "mods/map.jar", "resourcepacks/hd.zip"] {
            dir.write(f);
        }
        let d = descriptor();
        let parked = apply_tier(&dir.0, &d, "low").unwrap();
        let marker = next_marker(&d, "low", &[], &parked);
        assert_eq!(marker, ["mods/map.jar", "mods/shader.jar", "resourcepacks/hd.zip"]);

        let parked = apply_tier(&dir.0, &d, "high").unwrap();
        assert!(parked.is_empty());
        assert!(next_marker(&d, "high", &marker, &parked).is_empty());
    }

    #[test]
    fn a_mod_the_new_pack_removed_loses_its_parked_copy_and_marker_entry() {
        let dir = TempDir::new("orphan");
        dir.write("mods/gone.jar.disabled"); // parked by us, no tier mentions it any more
        dir.write("mods/shader.jar.disabled");
        let marked = ["mods/gone.jar".to_string(), "mods/shader.jar".to_string()];
        let kept = remove_orphans(&dir.0, &descriptor(), &marked);
        assert_eq!(kept, ["mods/shader.jar"]);
        assert!(!dir.exists("mods/gone.jar.disabled"));
        assert!(dir.exists("mods/shader.jar.disabled"));
    }

    #[test]
    fn a_players_own_disabled_file_survives_the_cleanup() {
        let dir = TempDir::new("player-disabled");
        dir.write("mods/mine.jar.disabled"); // not in the marker
        dir.write("mods/gone.jar.disabled"); // in the marker
        let kept = remove_orphans(&dir.0, &descriptor(), &["mods/gone.jar".to_string()]);
        assert!(kept.is_empty());
        assert!(dir.exists("mods/mine.jar.disabled"));
        assert!(!dir.exists("mods/gone.jar.disabled"));
        // no marker at all: nothing is deleted
        remove_orphans(&dir.0, &descriptor(), &[]);
        assert!(dir.exists("mods/mine.jar.disabled"));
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
