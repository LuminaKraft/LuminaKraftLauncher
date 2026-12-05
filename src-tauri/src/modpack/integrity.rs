//! Integrity verification module for modpack anti-cheat
//! 
//! This module provides:
//! - SHA256 hashing for individual files
//! - HMAC signing/verification to prevent tampering with stored hashes
//! - Integrity checking before launching official/partner modpacks

use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};
use std::collections::{HashMap, HashSet};
use sha2::{Sha256, Digest};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};

type HmacSha256 = Hmac<Sha256>;

/// Secret key for HMAC signing (embedded in binary).
///
/// SECURITY NOTE: This is NOT adversarial-grade anti-cheat. The secret can be extracted
/// from the binary via `strings`/disassembly, so a determined user can re-sign tampered
/// integrity data. The purpose here is to:
///   1. Signal "honest mistake" tampering (accidental file edits get caught)
///   2. Force a minimum effort threshold for cheaters
///   3. Combined with server-side ZIP SHA256 check at install time, catch most casual abuse
///
/// For real anti-cheat, integrity must be verified server-side (e.g., kicking on join
/// based on a server-trusted manifest), not client-side.
const HMAC_SECRET: &[u8] = b"LK_INTEGRITY_v1_8f3k2m9x4p7q1w6e";

/// Integrity data stored in instance metadata
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct IntegrityData {
    /// SHA256 hashes of all files in mods/ and resourcepacks/
    /// Key: relative path (e.g., "mods/example.jar"), Value: SHA256 hex
    pub file_hashes: HashMap<String, String>,
    /// HMAC signature of the file_hashes to prevent tampering
    pub signature: String,
    /// SHA256 of the original modpack ZIP (from server)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zip_sha256: Option<String>,
    /// Version of the integrity system (for future migrations)
    pub version: u32,
}

/// Result of integrity verification
#[derive(Debug)]
pub struct IntegrityResult {
    pub is_valid: bool,
    pub issues: Vec<IntegrityIssue>,
}

#[derive(Debug)]
pub enum IntegrityIssue {
    /// File hash doesn't match expected
    ModifiedFile { path: String, expected: String, actual: String },
    /// File exists but wasn't expected (unauthorized mod)
    UnauthorizedFile { path: String },
    /// Expected file is missing
    MissingFile { path: String },
    /// HMAC signature is invalid (metadata was tampered)
    InvalidSignature,
    /// Files could not be read (antivirus scan, file lock): not evidence of tampering
    ReadError { message: String },
}

impl IntegrityResult {
    pub fn valid() -> Self {
        Self { is_valid: true, issues: Vec::new() }
    }
    
    pub fn invalid(issues: Vec<IntegrityIssue>) -> Self {
        Self { is_valid: false, issues }
    }
}

/// Calculate SHA256 hash of a file using streaming to avoid memory overhead
pub fn hash_reader(file: impl std::io::Read) -> Result<String> {
    use std::io::{Read, BufReader};
    let mut reader = BufReader::with_capacity(64 * 1024, file);

    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 { break; }
        hasher.update(&buffer[..n]);
    }

    let result = hasher.finalize();
    Ok(hex::encode(result))
}

pub fn hash_file(path: &PathBuf) -> Result<String> {
    use std::io::{Read, BufReader};
    
    let file = std::fs::File::open(path)
        .map_err(|e| anyhow!("Failed to open file {}: {}", path.display(), e))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let n = reader.read(&mut buffer)
            .map_err(|e| anyhow!("Failed to read file {}: {}", path.display(), e))?;
        if n == 0 { break; }
        hasher.update(&buffer[..n]);
    }
    
    let result = hasher.finalize();
    Ok(hex::encode(result))
}

/// Folders the game or its mods write to while playing. Protecting them made the next
/// launch fail as "modified file" for every player, so they are never protected.
const RUNTIME_WRITTEN_DIRS: &[&str] = &[
    "config", "saves", "logs", "crash-reports", "screenshots", "backups", "debug",
    "downloads", "local", "journeymap", "xaeroworldmap", "xaerowaypoints", "xaerominimap",
    "schematics", "shaderpacks", ".fabric", ".mixin.out", ".cache",
    // Already handled by allow_custom_mods / allow_custom_resourcepacks
    "mods", "resourcepacks",
];

/// Files the game rewrites (settings, server list, caches)
const RUNTIME_WRITTEN_FILES: &[&str] = &[
    "options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat", "servers.dat_old",
    "usercache.json", "usernamecache.json", "realms_persistence.json",
];

/// Clean up the modpack's custom protected paths: normalise slashes, drop unsafe paths
/// (absolute, `..`) and paths the game changes by itself (see RUNTIME_WRITTEN_DIRS).
/// Every place that reads `custom_protected_paths` goes through this, so install,
/// cleanup and verification always agree on what is protected.
pub fn sanitize_protected_paths(paths: &Option<Vec<String>>) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for raw in paths.iter().flatten() {
        let normalised = raw.trim().replace('\\', "/");
        let cleaned = normalised.trim_start_matches("./").trim_end_matches('/');
        if cleaned.is_empty()
            || cleaned == "."
            || cleaned.starts_with('/')
            || cleaned.split('/').any(|part| part == ".." || part.is_empty())
            || (cleaned.len() >= 2 && cleaned.as_bytes()[1] == b':')
        {
            println!("⚠️ Ignoring unsafe protected path: {}", raw);
            continue;
        }
        let lower = cleaned.to_lowercase();
        let first = lower.split('/').next().unwrap_or("");
        let whole_runtime_dir = RUNTIME_WRITTEN_DIRS.contains(&lower.as_str());
        let inside_runtime_dir = first != "config" && RUNTIME_WRITTEN_DIRS.contains(&first);
        let file_name = lower.rsplit('/').next().unwrap_or("");
        if whole_runtime_dir || inside_runtime_dir || RUNTIME_WRITTEN_FILES.contains(&file_name) {
            println!("⚠️ Ignoring protected path the game changes while playing: {}", raw);
            continue;
        }
        if !result.iter().any(|p| p == cleaned) {
            result.push(cleaned.to_string());
        }
    }
    result
}

/// Whether `calculate_instance_hashes` looks at this path at launch: top-level jars in
/// `mods/`, top-level zips in `resourcepacks/` and the protected paths. The install-time
/// list also holds other files the pack owns (shader packs, nested jars) so the next
/// update can clean them up; checking those at launch reported them as missing and
/// blocked official packs that ship shaders.
pub(crate) fn is_checked_at_launch(path: &str, protected: &[String]) -> bool {
    let top_level = |dir: &str, ext: &str| {
        path.strip_prefix(dir)
            .is_some_and(|rest| !rest.contains('/') && rest.to_lowercase().ends_with(ext))
    };
    top_level("mods/", ".jar")
        || top_level("resourcepacks/", ".zip")
        || protected.iter().any(|p| path == p || path.starts_with(&format!("{}/", p)))
}

pub(crate) fn requires_managed_file(
    path: &str,
    allow_custom_mods: bool,
    allow_custom_resourcepacks: bool,
    protected: &[String],
) -> bool {
    if path.starts_with("mods/") {
        !allow_custom_mods
    } else if path.starts_with("resourcepacks/") {
        !allow_custom_resourcepacks
    } else {
        protected.iter().any(|parent| path == parent || path.strip_prefix(parent).is_some_and(|rest| rest.starts_with('/')))
    }
}

/// Calculate hashes for all managed directories in an instance (Parallelized)
pub fn calculate_instance_hashes(instance_dir: &Path, custom_protected_paths: &Option<Vec<String>>) -> Result<HashMap<String, String>> {
    use rayon::prelude::*;

    let mut dir_list = Vec::new();
    
    // Collect all files to hash first
    let mut collect_dir = |dir_name: &str, recursive: bool, ext_filter: Option<&str>| -> Result<()> {
        let root = instance_dir.join(dir_name);
        if !root.exists() { return Ok(()); }

        if recursive {
            let walker = walkdir::WalkDir::new(&root);
            for entry in walker {
                let entry = entry.map_err(|e| anyhow!("WalkDir error: {}", e))?;
                let path = entry.path();
                if path.is_file() {
                    let relative = path.strip_prefix(&root)
                        .map_err(|e| anyhow!("Prefix error: {}", e))?;
                    // Integrity keys always use '/': on Windows to_string_lossy() gives '\\',
                    // which never matched the install-time keys and blocked every launch.
                    // A protected path can be a single file (config/mymod.json): the walk then yields
                    // that file itself with an empty relative part, and its key is the path alone
                    let relative_str = if relative.as_os_str().is_empty() {
                        dir_name.replace('\\', "/")
                    } else {
                        format!("{}/{}", dir_name, relative.to_string_lossy()).replace('\\', "/")
                    };
                    dir_list.push((path.to_path_buf(), relative_str));
                }
            }
        } else {
            for entry in std::fs::read_dir(&root)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() {
                    if let Some(filter) = ext_filter {
                        if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(filter)) {
                            continue;
                        }
                    }
                    let filename = entry.file_name().to_string_lossy().into_owned();
                    let relative_path = format!("{}/{}", dir_name, filename);
                    dir_list.push((path.to_path_buf(), relative_path));
                }
            }
        }
        Ok(())
    };

    collect_dir("mods", false, Some("jar"))?;
    collect_dir("resourcepacks", false, Some("zip"))?;

    for p in sanitize_protected_paths(custom_protected_paths) {
        collect_dir(&p, true, None)?;
    }

    // Hash in parallel
    let results: Result<Vec<(String, String)>> = dir_list.into_par_iter()
        .map(|(path, rel_path)| {
            let hash = hash_file(&path)?;
            Ok((rel_path, hash))
        })
        .collect();

    Ok(results?.into_iter().collect())
}



/// Create HMAC signature for the file hashes
pub fn sign_hashes(hashes: &HashMap<String, String>) -> Result<String> {
    // Sort keys for deterministic signing
    let mut sorted_keys: Vec<&String> = hashes.keys().collect();
    sorted_keys.sort();
    
    // Create canonical string representation
    let mut data = String::new();
    for key in sorted_keys {
        data.push_str(key);
        data.push(':');
        data.push_str(&hashes[key]);
        data.push('\n');
    }
    
    sign_integrity_payload(data.as_bytes())
}

/// Sign another integrity record without changing the existing file inventory format.
pub(crate) fn sign_integrity_payload(data: &[u8]) -> Result<String> {
    let mut mac = HmacSha256::new_from_slice(HMAC_SECRET)
        .map_err(|e| anyhow!("Failed to create HMAC: {}", e))?;
    mac.update(data);
    let result = mac.finalize();
    
    Ok(hex::encode(result.into_bytes()))
}

/// Verify HMAC signature for the file hashes
pub fn verify_signature(hashes: &HashMap<String, String>, signature: &str) -> bool {
    match sign_hashes(hashes) {
        Ok(expected) => expected == signature,
        Err(_) => false,
    }
}

/// Create integrity data for an instance by scanning only managed files (Parallelized)
#[cfg(test)]
pub fn create_integrity_data_from_list(
    instance_dir: &Path, 
    managed_files: &HashSet<String>,
    zip_sha256: Option<String>
) -> Result<IntegrityData> {
    use rayon::prelude::*;

    let managed_list: Vec<String> = managed_files.iter().cloned().collect();
    
    let file_hashes_vec: Result<Vec<(String, String)>> = managed_list.into_par_iter()
        .filter_map(|rel_path| {
            let full_path = instance_dir.join(&rel_path);
            if full_path.exists() && full_path.is_file() {
                match hash_file(&full_path) {
                    Ok(hash) => Some(Ok((rel_path, hash))),
                    Err(e) => Some(Err(e)),
                }
            } else {
                None
            }
        })
        .collect();

    let file_hashes: HashMap<String, String> = file_hashes_vec?.into_iter().collect();
    let signature = sign_hashes(&file_hashes)?;
    
    Ok(IntegrityData {
        file_hashes,
        signature,
        zip_sha256,
        version: 2, // v2: Proper update flow - prevents legacy migration on next reinstall
    })
}

/// Compute the inventory against the exact files the stage will leave published.
pub(crate) fn staged_integrity(
    stage: &crate::utils::install_stage::InstallStage,
    managed: &HashSet<String>,
    zip_sha256: Option<String>,
) -> Result<IntegrityData> {
    let mut file_hashes = HashMap::new();
    for path in managed {
        if path.to_ascii_lowercase().ends_with(".disabled") {
            continue;
        }
        let file = stage.installed_file(Path::new(path))?
            .ok_or_else(|| anyhow!("INSTANCE_REQUIRED_FILE_MISSING: {path}"))?;
        file_hashes.insert(path.clone(), hash_reader(file)?);
    }
    let signature = sign_hashes(&file_hashes)?;
    Ok(IntegrityData { file_hashes, signature, zip_sha256, version: 2 })
}

/// Update the signed inventory from verified moves; the disk never supplies new reference hashes.
pub fn sync_tier_hashes(data: &mut IntegrityData, off: &[String], on: &[(String, String)]) -> Result<()> {
    for relative in off {
        data.file_hashes.remove(relative);
    }
    for (relative, hash) in on {
        data.file_hashes.remove(&format!("{relative}.disabled"));
        data.file_hashes.insert(relative.clone(), hash.clone());
    }
    if !off.is_empty() || !on.is_empty() {
        data.signature = sign_hashes(&data.file_hashes)?;
    }
    Ok(())
}

/// `verify_integrity` on the blocking thread pool. It hashes every mod (and can wait 1.5 s on
/// a retry), which must not hold a thread of the async runtime that serves the whole UI.
pub async fn verify_integrity_off_thread(
    instance_dir: PathBuf,
    integrity_data: IntegrityData,
    allow_custom_mods: bool,
    allow_custom_resourcepacks: bool,
    custom_protected_paths: Option<Vec<String>>,
) -> IntegrityResult {
    let joined = tokio::task::spawn_blocking(move || {
        verify_integrity(&instance_dir, &integrity_data, allow_custom_mods, allow_custom_resourcepacks, &custom_protected_paths)
    })
    .await;
    match joined {
        Ok(result) => result,
        // A panic is a bug, not tampering: say it could not be checked
        Err(e) => IntegrityResult::invalid(vec![IntegrityIssue::ReadError { message: format!("Verification task failed: {}", e) }]),
    }
}

/// Verify integrity of an instance
/// allow_custom_mods/resourcepacks: If true, don't report extra files as unauthorized
pub fn verify_integrity(
    instance_dir: &Path,
    integrity_data: &IntegrityData,
    allow_custom_mods: bool,
    allow_custom_resourcepacks: bool,
    custom_protected_paths: &Option<Vec<String>>,
) -> IntegrityResult {
    let mut issues = Vec::new();
    
    // First, verify the signature
    if !verify_signature(&integrity_data.file_hashes, &integrity_data.signature) {
        return IntegrityResult::invalid(vec![IntegrityIssue::InvalidSignature]);
    }
    
    // Calculate current hashes. A read failure is usually an antivirus scanning a jar:
    // retry once, and never report it as tampering.
    let current_hashes = match calculate_instance_hashes(instance_dir, custom_protected_paths) {
        Ok(h) => h,
        Err(first) => {
            eprintln!("Failed to calculate current hashes, retrying: {}", first);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            match calculate_instance_hashes(instance_dir, custom_protected_paths) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("Failed to calculate current hashes: {}", e);
                    return IntegrityResult::invalid(vec![IntegrityIssue::ReadError { message: e.to_string() }]);
                }
            }
        }
    };
    
    // Check for modified or missing files (skipping the categories the player may change)
    let protected = sanitize_protected_paths(custom_protected_paths);
    for (path, expected_hash) in &integrity_data.file_hashes {
        if !is_checked_at_launch(path, &protected) {
            continue;
        }
        if (allow_custom_mods && path.starts_with("mods/"))
            || (allow_custom_resourcepacks && path.starts_with("resourcepacks/"))
        {
            continue;
        }
        match current_hashes.get(path) {
            Some(actual_hash) => {
                if actual_hash != expected_hash {
                    issues.push(IntegrityIssue::ModifiedFile {
                        path: path.clone(),
                        expected: expected_hash.clone(),
                        actual: actual_hash.clone(),
                    });
                }
            }
            None => {
                issues.push(IntegrityIssue::MissingFile { path: path.clone() });
            }
        }
    }
    
    // Check for unauthorized files (only if custom files are not allowed)
    let protected = sanitize_protected_paths(custom_protected_paths);
    for path in current_hashes.keys() {
        if !integrity_data.file_hashes.contains_key(path)
            && requires_managed_file(path, allow_custom_mods, allow_custom_resourcepacks, &protected)
        {
            issues.push(IntegrityIssue::UnauthorizedFile { path: path.clone() });
        }
    }
    
    if issues.is_empty() {
        IntegrityResult::valid()
    } else {
        IntegrityResult::invalid(issues)
    }
}

/// Format integrity issues for display
pub fn format_issues(issues: &[IntegrityIssue]) -> Vec<String> {
    issues.iter().map(|issue| {
        match issue {
            IntegrityIssue::ModifiedFile { path, expected, actual } => {
                format!("Modified file: {} (expected: {}..., actual: {}...)", 
                    path,
                    &expected[..12.min(expected.len())],
                    &actual[..12.min(actual.len())]
                )
            }
            IntegrityIssue::UnauthorizedFile { path } => {
                format!("Unauthorized file: {}", path)
            }
            IntegrityIssue::MissingFile { path } => {
                format!("Missing file: {}", path)
            }
            IntegrityIssue::InvalidSignature => {
                "Invalid integrity signature (possible tampering)".to_string()
            }
            IntegrityIssue::ReadError { message } => {
                format!("Could not read some modpack files (an antivirus may be scanning them): {}", message)
            }
        }
    }).collect()
}

#[cfg(test)]
mod off_thread_tests {
    use super::*;

    #[tokio::test]
    async fn verifying_does_not_freeze_the_async_runtime() {
        let dir = std::env::temp_dir().join(format!("lk-integrity-thread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        let mut managed = HashSet::new();
        for i in 0..150 {
            std::fs::write(dir.join("mods").join(format!("m{}.jar", i)), vec![i as u8; 300 * 1024]).unwrap();
            managed.insert(format!("mods/m{}.jar", i));
        }
        let data = create_integrity_data_from_list(&dir, &managed, None).unwrap();

        // The test runtime has a single thread: if verification ran on it, this ticker could not
        // run until it was over
        let ticks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ticker = {
            let ticks = ticks.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    ticks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
        };
        let started = std::time::Instant::now();
        let result = verify_integrity_off_thread(dir.clone(), data, false, false, None).await;
        let ticks_during = ticks.load(std::sync::atomic::Ordering::SeqCst);
        ticker.abort();

        assert!(result.is_valid, "{:?}", result.issues);
        assert!(
            // A blocked runtime never ticks, however long the work takes; a free one ticks about
            // every 5-16 ms (Windows timers are coarse), so one tick is enough once it took a while
            ticks_during >= 1 || started.elapsed() < std::time::Duration::from_millis(50),
            "the runtime only ticked {} times in {:?}: it was blocked",
            ticks_during,
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn protected_subfolder_keys_use_forward_slashes() {
        let dir = std::env::temp_dir().join(format!("lk-integrity-test-{}", std::process::id()));
        let nested = dir.join("kubejs").join("server_scripts");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("x.js"), b"// test").unwrap();

        let hashes = calculate_instance_hashes(&dir, &Some(vec!["kubejs".to_string()])).unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        assert!(hashes.contains_key("kubejs/server_scripts/x.js"), "keys: {:?}", hashes.keys());
    }

    #[test]
    fn shader_packs_in_the_install_list_do_not_block_launch() {
        let dir = std::env::temp_dir().join(format!("lk-integrity-shaders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::create_dir_all(dir.join("shaderpacks")).unwrap();
        std::fs::write(dir.join("mods/a.jar"), b"mod").unwrap();
        std::fs::write(dir.join("shaderpacks/s.zip"), b"shader").unwrap();
        let managed: std::collections::HashSet<String> =
            ["mods/a.jar".to_string(), "shaderpacks/s.zip".to_string()].into_iter().collect();
        let data = create_integrity_data_from_list(&dir, &managed, None).unwrap();
        assert!(data.file_hashes.contains_key("shaderpacks/s.zip"), "kept for the next update's cleanup");

        let result = verify_integrity(&dir, &data, false, false, &None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(result.is_valid, "issues: {:?}", result.issues);
    }

    #[test]
    fn launch_check_covers_mods_resourcepacks_and_protected_paths_only() {
        let protected = vec!["kubejs".to_string()];
        assert!(is_checked_at_launch("mods/a.jar", &protected));
        assert!(is_checked_at_launch("resourcepacks/r.ZIP", &protected));
        assert!(is_checked_at_launch("kubejs/server_scripts/x.js", &protected));
        assert!(!is_checked_at_launch("shaderpacks/s.zip", &protected));
        assert!(!is_checked_at_launch("mods/nested/b.jar", &protected));
        assert!(!is_checked_at_launch("kubejsextra/y.js", &protected));
    }

    #[test]
    fn sign_hashes_is_deterministic_regardless_of_insertion_order() {
        let mut a: HashMap<String, String> = HashMap::new();
        a.insert("mods/a.jar".into(), "hash_a".into());
        a.insert("mods/b.jar".into(), "hash_b".into());
        a.insert("resourcepacks/c.zip".into(), "hash_c".into());

        let mut b: HashMap<String, String> = HashMap::new();
        b.insert("resourcepacks/c.zip".into(), "hash_c".into());
        b.insert("mods/b.jar".into(), "hash_b".into());
        b.insert("mods/a.jar".into(), "hash_a".into());

        let sig_a = sign_hashes(&a).unwrap();
        let sig_b = sign_hashes(&b).unwrap();
        assert_eq!(sig_a, sig_b, "HMAC must be deterministic given the same content");
    }

    #[test]
    fn verify_signature_accepts_correct_signature() {
        let mut h: HashMap<String, String> = HashMap::new();
        h.insert("mods/x.jar".into(), "deadbeef".into());
        let sig = sign_hashes(&h).unwrap();
        assert!(verify_signature(&h, &sig));
    }

    #[test]
    fn verify_signature_rejects_tampered_data() {
        let mut h: HashMap<String, String> = HashMap::new();
        h.insert("mods/x.jar".into(), "deadbeef".into());
        let sig = sign_hashes(&h).unwrap();
        // Tamper: modify a hash after signing
        h.insert("mods/x.jar".into(), "cafebabe".into());
        assert!(!verify_signature(&h, &sig));
    }

    #[test]
    fn verify_signature_rejects_invalid_signature_string() {
        let h: HashMap<String, String> = HashMap::new();
        assert!(!verify_signature(&h, "not-a-real-hmac"));
    }

    #[test]
    fn protected_paths_skip_folders_the_game_writes_to() {
        let paths = Some(vec![
            "config".to_string(),
            "saves/world".to_string(),
            "Logs".to_string(),
            "options.txt".to_string(),
            "mods".to_string(),
            "journeymap/data".to_string(),
        ]);
        assert!(sanitize_protected_paths(&paths).is_empty());
    }

    #[test]
    fn protected_paths_keep_static_folders_and_normalise_them() {
        let paths = Some(vec![
            "kubejs\\server_scripts\\".to_string(),
            "./defaultconfigs".to_string(),
            "config/mymod.json".to_string(),
            "kubejs/server_scripts".to_string(), // duplicate after normalising
        ]);
        assert_eq!(
            sanitize_protected_paths(&paths),
            vec!["kubejs/server_scripts", "defaultconfigs", "config/mymod.json"]
        );
    }

    #[test]
    fn protected_paths_reject_unsafe_paths() {
        let paths = Some(vec![
            "".to_string(),
            ".".to_string(),
            "../outside".to_string(),
            "kubejs/../../x".to_string(),
            "/etc".to_string(),
            "C:\\Windows".to_string(),
        ]);
        assert!(sanitize_protected_paths(&paths).is_empty());
        assert!(sanitize_protected_paths(&None).is_empty());
    }

    #[test]
    fn format_issues_produces_human_strings() {
        let issues = vec![
            IntegrityIssue::ModifiedFile {
                path: "mods/foo.jar".into(),
                expected: "abc123".into(),
                actual: "xyz789".into(),
            },
            IntegrityIssue::UnauthorizedFile { path: "mods/bar.jar".into() },
            IntegrityIssue::MissingFile { path: "mods/baz.jar".into() },
            IntegrityIssue::InvalidSignature,
        ];
        let formatted = format_issues(&issues);
        assert_eq!(formatted.len(), 4);
        assert!(formatted[0].contains("mods/foo.jar"));
        assert!(formatted[1].contains("mods/bar.jar"));
        assert!(formatted[2].contains("mods/baz.jar"));
        assert!(formatted[3].to_lowercase().contains("integridad") || formatted[3].to_lowercase().contains("integrity"));
    }
}

/// What the launch check reports for the situations players really hit: it must block real
/// changes and never block ordinary play.
#[cfg(test)]
mod launch_verification_tests {
    use super::*;

    /// Temp instance folder, removed when the test ends (even when it fails)
    struct Instance(PathBuf);

    impl Instance {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let dir = std::env::temp_dir().join(format!("lk-launch-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let instance = Instance(dir);
            for (path, content) in files {
                instance.write(path, content);
            }
            instance
        }

        fn write(&self, path: &str, content: &str) {
            let full = self.0.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, content).unwrap();
        }

        fn remove(&self, path: &str) {
            std::fs::remove_file(self.0.join(path)).unwrap();
        }

        /// Integrity data as the install would save it for these managed files
        fn data(&self, managed: &[&str]) -> IntegrityData {
            let set: HashSet<String> = managed.iter().map(|m| m.to_string()).collect();
            create_integrity_data_from_list(&self.0, &set, None).unwrap()
        }

        fn verify(&self, data: &IntegrityData, allow_mods: bool, allow_rp: bool, protected: &[&str]) -> IntegrityResult {
            let paths = if protected.is_empty() {
                None
            } else {
                Some(protected.iter().map(|p| p.to_string()).collect())
            };
            verify_integrity(&self.0, data, allow_mods, allow_rp, &paths)
        }
    }

    impl Drop for Instance {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn modified(r: &IntegrityResult, path: &str) -> bool {
        r.issues.iter().any(|i| matches!(i, IntegrityIssue::ModifiedFile { path: p, .. } if p == path))
    }
    fn unauthorized(r: &IntegrityResult, path: &str) -> bool {
        r.issues.iter().any(|i| matches!(i, IntegrityIssue::UnauthorizedFile { path: p } if p == path))
    }
    fn missing(r: &IntegrityResult, path: &str) -> bool {
        r.issues.iter().any(|i| matches!(i, IntegrityIssue::MissingFile { path: p } if p == path))
    }

    #[test]
    fn switching_a_mod_off_and_on_keeps_the_instance_valid() {
        let t = Instance::new("tier_sync", &[("mods/a.jar", "a"), ("mods/b.jar", "b")]);
        let mut data = t.data(&["mods/a.jar", "mods/b.jar"]);

        let reference = data.file_hashes["mods/b.jar"].clone();

        // Tier switches b.jar off: renamed on disk, so tracking must drop it
        std::fs::rename(t.0.join("mods/b.jar"), t.0.join("mods/b.jar.disabled")).unwrap();
        assert!(missing(&t.verify(&data, false, false, &[]), "mods/b.jar"), "stale data reports it missing");
        sync_tier_hashes(&mut data, &["mods/b.jar".to_string()], &[]).unwrap();
        assert!(t.verify(&data, false, false, &[]).is_valid);

        // ...and back on
        std::fs::rename(t.0.join("mods/b.jar.disabled"), t.0.join("mods/b.jar")).unwrap();
        sync_tier_hashes(&mut data, &[], &[("mods/b.jar".to_string(), reference)]).unwrap();
        assert!(t.verify(&data, false, false, &[]).is_valid);
        assert!(data.file_hashes.contains_key("mods/b.jar"));
    }

    #[test]
    fn an_untouched_instance_passes() {
        let inst = Instance::new("clean", &[("mods/a.jar", "a"), ("resourcepacks/r.zip", "r")]);
        let data = inst.data(&["mods/a.jar", "resourcepacks/r.zip"]);
        let result = inst.verify(&data, false, false, &[]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn an_edited_mod_is_reported_as_modified() {
        let inst = Instance::new("edited", &[("mods/a.jar", "original")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("mods/a.jar", "changed");
        let result = inst.verify(&data, false, false, &[]);
        assert!(!result.is_valid);
        assert!(modified(&result, "mods/a.jar"), "{:?}", result.issues);
    }

    #[test]
    fn a_deleted_mod_is_reported_as_missing() {
        let inst = Instance::new("deleted", &[("mods/a.jar", "a"), ("mods/b.jar", "b")]);
        let data = inst.data(&["mods/a.jar", "mods/b.jar"]);
        inst.remove("mods/b.jar");
        let result = inst.verify(&data, false, false, &[]);
        assert!(missing(&result, "mods/b.jar"), "{:?}", result.issues);
        assert!(!missing(&result, "mods/a.jar"));
    }

    #[test]
    fn an_extra_mod_is_blocked_only_when_the_pack_forbids_custom_mods() {
        let inst = Instance::new("extra", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("mods/cheat.jar", "x");

        let strict = inst.verify(&data, false, false, &[]);
        assert!(unauthorized(&strict, "mods/cheat.jar"), "{:?}", strict.issues);

        let open = inst.verify(&data, true, true, &[]);
        assert!(open.is_valid, "{:?}", open.issues);
    }

    #[test]
    fn with_custom_mods_allowed_the_pack_mods_may_be_swapped_or_removed() {
        // "Open" mode by design: the player may replace or delete mods, so neither an edited nor a
        // missing pack mod blocks launch (verify_integrity skips the categories the player may change)
        let inst = Instance::new("open", &[("mods/a.jar", "a"), ("mods/b.jar", "b")]);
        let data = inst.data(&["mods/a.jar", "mods/b.jar"]);
        inst.write("mods/a.jar", "replaced");
        inst.remove("mods/b.jar");
        let result = inst.verify(&data, true, false, &[]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn an_uppercase_jar_extension_is_still_checked() {
        let inst = Instance::new("upper", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("mods/Sneaky.JAR", "x");
        let result = inst.verify(&data, false, false, &[]);
        assert!(unauthorized(&result, "mods/Sneaky.JAR"), "{:?}", result.issues);
    }

    #[test]
    fn files_that_are_not_jars_in_mods_do_not_block_launch() {
        // A disabled mod and a readme dropped in mods/ never load as mods
        let inst = Instance::new("notjars", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("mods/b.jar.disabled", "x");
        inst.write("mods/README.txt", "x");
        let result = inst.verify(&data, false, false, &[]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn editing_configs_and_game_files_never_blocks_launch() {
        let inst = Instance::new(
            "gamefiles",
            &[("mods/a.jar", "a"), ("config/mod.toml", "v1"), ("options.txt", "fov:70")],
        );
        let data = inst.data(&["mods/a.jar"]);
        inst.write("config/mod.toml", "v2");
        inst.write("options.txt", "fov:90");
        inst.write("saves/world/level.dat", "x");
        inst.write("logs/latest.log", "x");
        let result = inst.verify(&data, false, false, &[]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn a_protected_path_the_game_rewrites_is_ignored_so_it_cannot_block_everyone() {
        let inst = Instance::new("volatile", &[("mods/a.jar", "a"), ("config/mod.toml", "v1")]);
        let data = inst.data(&["mods/a.jar", "config/mod.toml"]);
        inst.write("config/mod.toml", "v2");
        // "config" is on the never-protect list: even listed as protected it is not enforced
        let result = inst.verify(&data, false, false, &["config"]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn protected_paths_are_enforced_even_when_custom_mods_are_allowed() {
        let inst = Instance::new(
            "protected",
            &[("mods/a.jar", "a"), ("kubejs/server_scripts/rules.js", "ok")],
        );
        let data = inst.data(&["mods/a.jar", "kubejs/server_scripts/rules.js"]);
        let protected = ["kubejs/server_scripts"];

        let clean = inst.verify(&data, true, true, &protected);
        assert!(clean.is_valid, "{:?}", clean.issues);

        inst.write("kubejs/server_scripts/rules.js", "edited");
        inst.write("kubejs/server_scripts/new.js", "added");
        let result = inst.verify(&data, true, true, &protected);
        assert!(modified(&result, "kubejs/server_scripts/rules.js"), "{:?}", result.issues);
        assert!(unauthorized(&result, "kubejs/server_scripts/new.js"), "{:?}", result.issues);

        inst.remove("kubejs/server_scripts/rules.js");
        let gone = inst.verify(&data, true, true, &protected);
        assert!(missing(&gone, "kubejs/server_scripts/rules.js"), "{:?}", gone.issues);
    }

    #[test]
    fn a_protected_path_that_is_a_single_file_passes_when_untouched() {
        // sanitize_protected_paths keeps file paths such as config/mymod.json
        let inst = Instance::new("filepath", &[("mods/a.jar", "a"), ("config/mymod.json", "{}")]);
        let data = inst.data(&["mods/a.jar", "config/mymod.json"]);
        let result = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn a_protected_single_file_is_reported_when_edited() {
        let inst = Instance::new("filepath-edit", &[("mods/a.jar", "a"), ("config/mymod.json", "{}")]);
        let data = inst.data(&["mods/a.jar", "config/mymod.json"]);
        inst.write("config/mymod.json", "{\"cheat\":true}");
        let result = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(modified(&result, "config/mymod.json"), "{:?}", result.issues);
    }

    #[test]
    fn a_protected_single_file_the_player_adds_is_unauthorized() {
        // The pack protects config/mymod.json but did not ship it: creating it later must be reported
        let inst = Instance::new("filepath-added", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        let clean = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(clean.is_valid, "{:?}", clean.issues);

        inst.write("config/mymod.json", "{}");
        let result = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(unauthorized(&result, "config/mymod.json"), "{:?}", result.issues);
    }

    #[test]
    fn a_file_next_to_a_protected_single_file_is_not_reported() {
        let inst = Instance::new("filepath-sibling", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("config/mymod.json.bak", "{}");
        inst.write("config/other.json", "{}");
        let result = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn a_protected_single_file_is_reported_when_deleted() {
        let inst = Instance::new("filepath-gone", &[("mods/a.jar", "a"), ("config/mymod.json", "{}")]);
        let data = inst.data(&["mods/a.jar", "config/mymod.json"]);
        inst.remove("config/mymod.json");
        let result = inst.verify(&data, false, false, &["config/mymod.json"]);
        assert!(missing(&result, "config/mymod.json"), "{:?}", result.issues);
    }

    #[test]
    fn mods_and_resourcepacks_in_subfolders_of_the_install_list_do_not_block_launch() {
        let inst = Instance::new(
            "nested",
            &[("mods/a.jar", "a"), ("mods/sub/b.jar", "b"), ("resourcepacks/pack/r.zip", "r")],
        );
        let data = inst.data(&["mods/a.jar", "mods/sub/b.jar", "resourcepacks/pack/r.zip"]);
        let result = inst.verify(&data, false, false, &[]);
        assert!(result.is_valid, "{:?}", result.issues);
    }

    #[test]
    fn an_uppercase_zip_extension_in_resourcepacks_is_still_checked() {
        let inst = Instance::new("upperzip", &[("mods/a.jar", "a")]);
        let data = inst.data(&["mods/a.jar"]);
        inst.write("resourcepacks/Extra.ZIP", "x");
        let result = inst.verify(&data, false, false, &[]);
        assert!(unauthorized(&result, "resourcepacks/Extra.ZIP"), "{:?}", result.issues);
    }

    #[test]
    fn edited_integrity_data_is_rejected_before_looking_at_files() {
        let inst = Instance::new("signature", &[("mods/a.jar", "a")]);
        let mut data = inst.data(&["mods/a.jar"]);
        // Someone edits instance.json to approve a different hash without re-signing
        data.file_hashes.insert("mods/a.jar".to_string(), "0".repeat(64));
        let result = inst.verify(&data, false, false, &[]);
        assert!(!result.is_valid);
        assert!(matches!(result.issues.as_slice(), [IntegrityIssue::InvalidSignature]), "{:?}", result.issues);
    }

    #[test]
    fn the_player_can_toggle_custom_resourcepacks_without_touching_mods_protection() {
        let inst = Instance::new("rp", &[("mods/a.jar", "a"), ("resourcepacks/r.zip", "r")]);
        let data = inst.data(&["mods/a.jar", "resourcepacks/r.zip"]);
        inst.write("resourcepacks/extra.zip", "x");
        inst.write("mods/extra.jar", "x");
        // Resource packs open, mods locked: only the mod is reported
        let result = inst.verify(&data, false, true, &[]);
        assert!(unauthorized(&result, "mods/extra.jar"), "{:?}", result.issues);
        assert!(!unauthorized(&result, "resourcepacks/extra.zip"), "{:?}", result.issues);
    }
}
