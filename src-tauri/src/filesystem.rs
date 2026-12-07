use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::fs;
use std::io::Write;
use anyhow::{Context, Result, anyhow};
use crate::utils::instance_fs::Directory;
use chrono::{DateTime, Utc};
use crate::InstanceMetadata;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Get the path to the launcher data directory
pub fn get_launcher_data_dir() -> Result<PathBuf> {
    // Default %APPDATA%\LKLauncher, or the folder the player chose (see paths.rs)
    let launcher_dir = crate::paths::launcher_root()?;

    // Ensure the directory exists
    fs::create_dir_all(&launcher_dir)?;

    Ok(launcher_dir)
}

/// Get the path to instances directory
pub fn get_instances_dir() -> Result<PathBuf> {
    let launcher_dir = get_launcher_data_dir()?;
    let instances_dir = launcher_dir.join("instances");

    // Ensure the directory exists
    fs::create_dir_all(&instances_dir)?;

    Ok(instances_dir)
}

/// Migrate data from old caches/modpacks to new meta/modpacks location
/// This is called on app startup to ensure backward compatibility
pub fn migrate_caches_to_meta() -> Result<()> {
    let launcher_dir = get_launcher_data_dir()?;
    let old_path = launcher_dir.join("caches").join("modpacks");
    let new_path = launcher_dir.join("meta").join("modpacks");

    // Only migrate if old path exists and new path doesn't
    if old_path.exists() && !new_path.exists() {
        // Ensure parent directory exists
        if let Some(parent) = new_path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Move the directory
        fs::rename(&old_path, &new_path)
            .map_err(|e| anyhow!("Failed to migrate caches/modpacks to meta/modpacks: {}", e))?;

        println!("✅ Migrated caches/modpacks/ → meta/modpacks/");

        // Try to remove the old caches directory if it's empty
        let caches_dir = launcher_dir.join("caches");
        if caches_dir.exists() {
            if let Ok(entries) = fs::read_dir(&caches_dir) {
                if entries.count() == 0 {
                    let _ = fs::remove_dir(&caches_dir);
                    println!("🗑️ Removed empty caches/ directory");
                }
            }
        }
    }

    Ok(())
}

/// Get the path to a specific instance directory by modpack ID
/// This function now looks up instances by their metadata to find the correct folder
pub fn get_instance_dir(modpack_id: &str) -> Result<PathBuf> {
    resolve_instance_dir(modpack_id, false)
}

pub fn get_instance_dir_for_removal(modpack_id: &str) -> Result<PathBuf> {
    resolve_instance_dir(modpack_id, true)
}

fn resolve_instance_dir(modpack_id: &str, removing: bool) -> Result<PathBuf> {
    crate::validate_modpack_id(modpack_id).map_err(|error| anyhow!(error))?;
    let instances_dir = get_instances_dir()?;
    let root = Directory::root(instances_dir.parent().context("Missing data root")?)?;
    let instances = root.dir(std::path::Path::new("instances"), false)?;
    let key = crate::launcher::instance_key(modpack_id, &instances)?;
    let id_lock = id_metadata_lock(&root, &key)?;
    required_metadata_lock(&id_lock)?;
    resolve_instance_dir_locked(modpack_id, removing, &instances_dir, &root, &instances)
}

fn resolve_instance_dir_locked(
    modpack_id: &str, removing: bool, instances_dir: &std::path::Path,
    root: &Directory, instances: &Directory,
) -> Result<PathBuf> {
    let mut matched = None;
    let mut occupied = false;
    let direct = std::path::Path::new(modpack_id);
    let direct_identity = match instances.probe_child_identity(direct.as_os_str()) {
        Ok(identity) => Some(identity),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };

    for entry in instances.names()? {
        let name = std::path::Path::new(&entry);
        let lock = folder_metadata_lock(root, instances, &entry)?;
        let Some(_folder_snapshot) = try_metadata_read(lock)? else {
            let direct_name = metadata_folder_key(instances, &entry)? == metadata_folder_key(instances, direct.as_os_str())?;
            let direct_alias = direct_identity.as_ref().is_some_and(|id| {
                instances.probe_child_identity(&entry).is_ok_and(|candidate| &candidate == id)
            });
            if direct_name || direct_alias {
                return Err(anyhow!("INSTALL_IN_PROGRESS"));
            }
            continue;
        };
        let folder = match instances.dir(name, false) {
            Ok(dir) => dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                eprintln!("Skipping unrelated instance path {}: {error}", name.display());
                continue;
            }
        };
        let is_direct = direct_identity.as_ref().is_some_and(|id| folder.identity().is_ok_and(|folder| &folder == id));
        let file = match folder.read(std::path::Path::new("instance.json")) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) if is_direct => return Err(error).with_context(|| format!("INSTANCE_METADATA_UNREADABLE: {}", name.display())),
            Err(error) => {
                eprintln!("Skipping unrelated unreadable instance {}: {error}", name.display());
                continue;
            }
        };
        let metadata: InstanceMetadata = match serde_json::from_reader(file) {
            Ok(metadata) => metadata,
            Err(error) if is_direct && !removing => {
                return Err(error).with_context(|| format!("INSTANCE_METADATA_UNREADABLE: {}", name.display()));
            }
            Err(error) => {
                eprintln!("Skipping malformed instance {}: {error}", name.display());
                continue;
            }
        };
        let matches = metadata.id == modpack_id || (is_direct && metadata.id.eq_ignore_ascii_case(modpack_id));
        if matches && matched.replace(instances_dir.join(name)).is_some() {
            return Err(anyhow!("INSTANCE_METADATA_UNREADABLE: multiple folders for {modpack_id}"));
        }
        occupied |= !matches && is_direct;
    }

    // If not found, fall back to using the ID as folder name (for backwards compatibility)
    if let Some(path) = matched {
        return Ok(path);
    }
    if occupied {
        return Err(anyhow!("INSTANCE_METADATA_UNREADABLE: folder belongs to a different instance: {modpack_id}"));
    }
    Ok(instances_dir.join(modpack_id))
}

pub(crate) fn id_metadata_lock(root: &Directory, key: &str) -> Result<fs::File> {
    metadata_lock_file(root, ".instance-metadata-locks", key.as_bytes())
}

pub(crate) fn folder_metadata_lock(
    root: &Directory, parent: &Directory, name: &std::ffi::OsStr,
) -> Result<fs::File> {
    metadata_lock_file(root, ".instance-folder-locks", metadata_folder_key(parent, name)?.as_encoded_bytes())
}

fn metadata_folder_key(parent: &Directory, name: &std::ffi::OsStr) -> Result<std::ffi::OsString> {
    if parent.case_sensitive()? {
        return Ok(name.to_owned());
    }
    if let Some(name) = name.to_str() {
        return Ok(name.to_lowercase().into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let mut folded = Vec::new();
        for unit in char::decode_utf16(name.encode_wide()) {
            match unit {
                Ok(character) => {
                    for lower in character.to_lowercase() {
                        folded.extend_from_slice(lower.encode_utf16(&mut [0; 2]));
                    }
                }
                Err(error) => folded.push(error.unpaired_surrogate()),
            }
        }
        Ok(std::ffi::OsString::from_wide(&folded))
    }
    #[cfg(not(windows))]
    Ok(name.to_owned())
}

fn metadata_lock_file(root: &Directory, namespace: &str, key: &[u8]) -> Result<fs::File> {
    use sha2::{Digest, Sha256};
    let locks = root.dir(std::path::Path::new(namespace), true)?;
    Ok(locks.lock_file(std::path::Path::new(&hex::encode(Sha256::digest(key))))?)
}

fn try_metadata_read(file: fs::File) -> Result<Option<fs::File>> {
    match file.try_lock_shared() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn required_metadata_lock(file: &fs::File) -> Result<()> {
    file.try_lock_shared().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => anyhow!("INSTALL_IN_PROGRESS"),
        error => error.into(),
    })
}

/// Save instance metadata to disk
pub async fn save_instance_metadata(metadata: &InstanceMetadata) -> Result<()> {
    let instance_dir = get_instance_dir(&metadata.id)?;

    // Ensure the instance directory exists
    let root = crate::paths::launcher_root()?;
    let directory = Directory::root(&root)?.dir(instance_dir.strip_prefix(&root)?, true)?;

    let metadata_path = instance_dir.join("instance.json");
    let staging = tempfile::tempdir_in(&instance_dir)?;
    let temporary_path = staging.path().join("instance.json");
    let mut temporary = fs::File::create_new(&temporary_path)?;
    serde_json::to_writer_pretty(&mut temporary, metadata)?;
    temporary.flush()?;
    temporary.sync_all()?;
    drop(temporary);
    // On Windows std can replace a destination that a reader holds with
    // FILE_SHARE_DELETE, including when MoveFileExW alone rejects it.
    fs::rename(&temporary_path, metadata_path)?;
    directory.sync()?;

    Ok(())
}

/// Save minimal modpack metadata to cache for display purposes
/// Only saves UI-relevant data: name, logo, backgroundImage, shortDescription, description, urlModpackZip
/// Technical data (version, modloader, etc.) comes from instance.json
/// IMPORTANT: Preserves existing values if new values are empty (for updates)
pub async fn save_modpack_metadata(modpack: &crate::Modpack) -> Result<()> {
    let launcher_dir = get_launcher_data_dir()?;
    let meta_dir = launcher_dir.join("meta").join("modpacks");

    // Ensure meta directory exists
    tokio::fs::create_dir_all(&meta_dir).await?;

    let metadata_path = meta_dir.join(format!("{}.json", modpack.id));

    // Load existing metadata to preserve values that shouldn't be overwritten
    let existing_data: Option<serde_json::Value> = if metadata_path.exists() {
        match tokio::fs::read_to_string(&metadata_path).await {
            Ok(content) => serde_json::from_str(&content).ok(),
            Err(_) => None,
        }
    } else {
        None
    };

    // Helper to get existing value or default
    let get_existing = |key: &str| -> String {
        existing_data
            .as_ref()
            .and_then(|d| d.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };

    // Use new value if not empty, otherwise preserve existing
    let name = if modpack.name.is_empty() { get_existing("name") } else { modpack.name.clone() };
    let logo = if modpack.logo.is_empty() { get_existing("logo") } else { modpack.logo.clone() };
    let background = if modpack.banner_url.is_empty() { get_existing("backgroundImage") } else { modpack.banner_url.clone() };
    let short_desc = if modpack.short_description.is_empty() { get_existing("shortDescription") } else { modpack.short_description.clone() };
    let description = if modpack.description.is_empty() { get_existing("description") } else { modpack.description.clone() };
    
    // urlModpackZip: only save if it's a valid HTTP URL, otherwise preserve existing
    let url_to_save = if modpack.url_modpack_zip.starts_with("http") {
        modpack.url_modpack_zip.clone()
    } else {
        get_existing("urlModpackZip")
    };
    
    let cache_data = serde_json::json!({
        "name": name,
        "logo": logo,
        "backgroundImage": background,
        "shortDescription": short_desc,
        "description": description,
        "urlModpackZip": url_to_save
    });

    let metadata_json = serde_json::to_string_pretty(&cache_data)?;
    tokio::fs::write(&metadata_path, metadata_json).await?;

    Ok(())
}

/// Load instance metadata from disk
pub async fn get_instance_metadata(modpack_id: &str) -> Result<Option<InstanceMetadata>> {
    crate::validate_modpack_id(modpack_id).map_err(|error| anyhow!(error))?;
    let instances_dir = get_instances_dir()?;
    let store = Directory::root(instances_dir.parent().context("Missing data root")?)?;
    let instances = store.dir(std::path::Path::new("instances"), false)?;
    let key = crate::launcher::instance_key(modpack_id, &instances)?;
    let id_lock = id_metadata_lock(&store, &key)?;
    required_metadata_lock(&id_lock)?;
    let instance_dir = resolve_instance_dir_locked(modpack_id, false, &instances_dir, &store, &instances)?;
    let name = instance_dir.file_name().context("Missing instance folder name")?;
    let folder_lock = folder_metadata_lock(&store, &instances, name)?;
    required_metadata_lock(&folder_lock)?;
    let relative = std::path::Path::new(name).join("instance.json");
    match instances.read(&relative) {
        Ok(file) => {
            let mut metadata: InstanceMetadata = serde_json::from_reader(file)
                .with_context(|| format!("INSTANCE_METADATA_UNREADABLE: {modpack_id}"))?;
            metadata.tier_parked_proof = crate::modpack::tiers::TierParkedProof::verify_for_instance(
                metadata.tier_parked_proof.take(), &metadata.id,
            );
            Ok(Some(metadata))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Delete cache for a modpack (images and metadata)
pub async fn delete_modpack_cache(modpack_id: &str) -> Result<()> {
    let launcher_dir = crate::paths::launcher_root()?;

    // Delete modpack meta directory
    let meta_dir = launcher_dir
        .join("meta")
        .join("modpacks")
        .join(modpack_id);

    if meta_dir.exists() {
        fs::remove_dir_all(&meta_dir)
            .map_err(|e| anyhow!("Failed to delete modpack metadata: {}", e))?;
        println!("✓ Deleted metadata for modpack: {}", modpack_id);
    }

    // Delete modpack metadata JSON
    let metadata_path = launcher_dir
        .join("meta")
        .join("modpacks")
        .join(format!("{}.json", modpack_id));

    if metadata_path.exists() {
        fs::remove_file(&metadata_path)
            .map_err(|e| anyhow!("Failed to delete modpack metadata: {}", e))?;
        println!("✓ Deleted metadata for modpack: {}", modpack_id);
    }

    Ok(())
}

/// Delete an instance and all its files
pub async fn delete_instance(modpack_id: &str) -> Result<()> {
    let instance_dir = get_instance_dir(modpack_id)?;

    // Delete cache files first (non-fatal if fails)
    if let Err(e) = delete_modpack_cache(modpack_id).await {
        eprintln!("⚠️ Warning: Failed to clean cache: {}", e);
    }

    if !instance_dir.exists() {
        println!("Directory doesn't exist, nothing to delete: {:?}", instance_dir);
        return Ok(());
    }

    println!("Attempting to delete directory: {:?}", instance_dir);

    // Try to get directory metadata to check permissions
    match fs::metadata(&instance_dir) {
        Ok(metadata) => {
            println!("Directory metadata - readonly: {}, is_dir: {}", metadata.permissions().readonly(), metadata.is_dir());
        },
        Err(e) => {
            println!("Could not read directory metadata: {}", e);
        }
    }

    // Attempt deletion with detailed error reporting
    match fs::remove_dir_all(&instance_dir) {
        Ok(_) => {
            println!("Directory deleted successfully");
            Ok(())
        },
        Err(e) => {
            let error_kind = e.kind();
            let error_msg = format!("Failed to delete directory: {} (kind: {:?})", e, error_kind);
            println!("❌ {}", error_msg);

            // Try to provide more specific error information for macOS
            match error_kind {
                std::io::ErrorKind::PermissionDenied => {
                    Err(anyhow!("Permission denied: Cannot delete modpack files. Please check that the launcher has proper permissions or try running as administrator."))
                },
                std::io::ErrorKind::NotFound => {
                    // Directory was already deleted, consider this success
                    println!("Directory was already deleted during removal process");
                    Ok(())
                },
                _ => {
                    Err(anyhow!("{}", error_msg))
                }
            }
        }
    }
}

/// Remove a modpack completely (alias for delete_instance for clarity)
pub async fn remove_modpack_completely(modpack_id: &str) -> Result<()> {
    println!("🗑️ Starting removal process for modpack: {}", modpack_id);
    
    // Get the instance directory path first to check if it exists
    let instance_dir = match get_instance_dir(modpack_id) {
        Ok(dir) => {
            println!("📁 Instance directory path: {:?}", dir);
            dir
        },
        Err(e) => {
            println!("❌ Error getting instance directory: {}", e);
            return Err(e);
        }
    };
    
    // Check if directory exists before trying to delete
    if !instance_dir.exists() {
        println!("⚠️ Instance directory does not exist: {:?}", instance_dir);
        return Ok(()); // Consider this a success since the goal is achieved
    }
    
    println!("🔍 Directory exists, proceeding with deletion...");
    
    // Use the existing delete_instance function
    match delete_instance(modpack_id).await {
        Ok(_) => {
            println!("✅ Modpack {} removed successfully", modpack_id);
            
            // Double-check that the directory was actually deleted
            if instance_dir.exists() {
                println!("⚠️ Warning: Directory still exists after deletion attempt");
                return Err(anyhow!("Directory was not completely removed"));
    }
    
    Ok(())
        },
        Err(e) => {
            println!("❌ Error during deletion: {}", e);
            Err(e)
        }
    }
}

/// Calculate the total size of an instance
#[allow(dead_code)]
pub async fn get_instance_size(modpack_id: &str) -> Result<u64> {
    let instance_dir = get_instance_dir(modpack_id)?;
    
    if !instance_dir.exists() {
        return Ok(0);
    }
    
    calculate_dir_size_sync(&instance_dir)
}

/// Calculate directory size recursively using synchronous operations
#[allow(dead_code)]
fn calculate_dir_size_sync(dir: &PathBuf) -> Result<u64> {
    let mut total_size = 0u64;
    
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(0),
    };
    
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let metadata = entry.metadata()?;
        
        if metadata.is_file() {
            total_size += metadata.len();
        } else if metadata.is_dir() {
            total_size += calculate_dir_size_sync(&path)?;
        }
    }
    
    Ok(total_size)
}

/// Try to fix instance name by reading from manifest.json or minecraftinstance.json
fn try_fix_instance_name(instance_dir: &std::path::Path, metadata: &mut InstanceMetadata) -> Result<bool> {
    // Only try to fix if name is same as ID (which implies it's using the folder name)
    if metadata.name != metadata.id {
        return Ok(false);
    }

    let mut new_name = None;

    // Try manifest.json first
    let manifest_path = instance_dir.join("manifest.json");
    if manifest_path.exists() {
        if let Ok(content) = fs::read_to_string(&manifest_path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(name) = json.get("name").and_then(|n| n.as_str()) {
                    new_name = Some(name.to_string());
                }
            }
        }
    }

    // Try minecraftinstance.json if manifest.json didn't work
    if new_name.is_none() {
        let instance_cfg_path = instance_dir.join("minecraftinstance.json");
        if instance_cfg_path.exists() {
            if let Ok(content) = fs::read_to_string(&instance_cfg_path) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(name) = json.get("name").and_then(|n| n.as_str()) {
                        new_name = Some(name.to_string());
                    }
                }
            }
        }
    }

    if let Some(name) = new_name {
        if name != metadata.name {
            println!("🔧 Auto-fixing instance name for {}: {} -> {}", metadata.id, metadata.name, name);
            metadata.name = name;
            
            // Save the updated metadata
            let metadata_path = instance_dir.join("instance.json");
            let metadata_json = serde_json::to_string_pretty(metadata)?;
            let mut file = fs::File::create(metadata_path)?;
            file.write_all(metadata_json.as_bytes())?;
            
            return Ok(true);
        }
    }

    Ok(false)
}

/// List all installed instances
#[allow(dead_code)]
pub async fn list_instances() -> Result<Vec<InstanceMetadata>> {
    let root = get_launcher_data_dir()?;
    let _ = get_instances_dir()?;
    let store = Directory::root(&root)?;
    let dir = store.dir(std::path::Path::new("instances"), false)?;
    let mut instances = Vec::new();
    for entry in dir.names()? {
        let lock = folder_metadata_lock(&store, &dir, &entry)?;
        required_metadata_lock(&lock)?;
        let relative = std::path::Path::new(&entry).join("instance.json");
        match dir.read(&relative) {
            Ok(file) => match serde_json::from_reader::<_, InstanceMetadata>(file) {
                Ok(metadata) => instances.push(metadata),
                Err(error) => eprintln!("Skipping malformed instance {}: {error}", relative.display()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => eprintln!("Skipping unreadable instance {}: {error}", relative.display()),
        }
    }
    for metadata in instances.iter_mut().filter(|metadata| metadata.name == metadata.id) {
        let Ok(_guard) = crate::launcher::InstallGuard::acquire(&metadata.id) else { continue };
        let Some(mut current) = get_instance_metadata(&metadata.id).await? else { continue };
        let path = get_instance_dir(&metadata.id)?;
        if try_fix_instance_name(&path, &mut current)? {
            save_instance_metadata(&current).await?;
        }
        *metadata = current;
    }
    Ok(instances)
}

/// Create the instance metadata object
#[allow(dead_code)]
pub fn create_instance_metadata(
    id: String,
    name: String,
    version: String,
    modloader: String,
    modloader_version: String,
    minecraft_version: String,
) -> InstanceMetadata {
    InstanceMetadata {
        id,
        name,
        version,
        installed_at: Utc::now().to_rfc3339(),
        modloader,
        modloader_version,
        minecraft_version,
        recommended_ram: None,
        ram_allocation: Some("global".to_string()),
        custom_ram: None,
        integrity: None,
        category: None,
        allow_custom_mods: Some(true),
        allow_custom_resourcepacks: Some(true),
        custom_protected_paths: None,
        jvm_profile: None,
        java_distribution: None,
        tier: None,
        tier_parked: None,
        tier_parked_proof: None,
    }
}

/// Copies the choices the player made on an instance into its regenerated metadata
/// (install, update and repair rebuild instance.json from the modpack).
/// RAM: "custom" and "global" were chosen by the player and are kept; "recommended"
/// (or a missing value) takes the new default, so a new recommended RAM from the
/// updated modpack is picked up.
pub fn carry_over_user_fields(old: &InstanceMetadata, new: &mut InstanceMetadata) {
    new.jvm_profile = old.jvm_profile.clone();
    new.java_distribution = old.java_distribution.clone();
    // Remembered even when not in use, so the "custom" slider keeps its value
    if old.custom_ram.is_some() {
        new.custom_ram = old.custom_ram;
    }
    match old.ram_allocation.as_deref() {
        Some("custom") if old.custom_ram.is_some() => new.ram_allocation = Some("custom".to_string()),
        Some("global") => new.ram_allocation = Some("global".to_string()),
        _ => {}
    }
}

/// Check if an instance exists
#[allow(dead_code)]
pub async fn instance_exists(modpack_id: &str) -> bool {
    let instance_dir = get_instance_dir(modpack_id);
    
    match instance_dir {
        Ok(dir) => dir.exists(),
        Err(_) => false,
    }
}

/// Get the last modified time of an instance
#[allow(dead_code)]
pub async fn get_instance_last_modified(modpack_id: &str) -> Result<Option<DateTime<Utc>>> {
    let instance_dir = get_instance_dir(modpack_id)?;
    let metadata_path = instance_dir.join("instance.json");

    if !metadata_path.exists() {
        return Ok(None);
    }

    let metadata = fs::metadata(metadata_path)?;
    let modified = metadata.modified()?;
    let datetime: DateTime<Utc> = modified.into();

    Ok(Some(datetime))
}

/// Folder inside the overrides that a file added by hand goes into, by its extension
fn override_folder(path: &Path) -> Option<&'static str> {
    match path.extension().and_then(|s| s.to_str()) {
        Some("jar") => Some("mods"),
        Some("zip") => Some("resourcepacks"),
        _ => None,
    }
}

/// Create a new modpack ZIP with files added to its overrides
///
/// `.jar` files go to `overrides/mods/` and `.zip` files to `overrides/resourcepacks/`,
/// replacing an entry with the same path; other extensions are ignored.
/// Everything is streamed from disk: the original entries are copied as they are,
/// without decompressing them. The output only appears once it is complete, so it may
/// be the original file itself. Blocking: call it from a blocking thread.
///
/// `progress` receives `(stage, message, current, total)`.
pub fn create_modpack_with_overrides(
    original_zip_path: &Path,
    added_files: &[PathBuf],
    output_zip_path: &Path,
    progress: impl Fn(&str, &str, usize, usize),
) -> Result<()> {
    let mut partial = output_zip_path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);

    let result = write_zip_with_overrides(original_zip_path, added_files, &partial, &progress)
        .and_then(|total| {
            fs::rename(&partial, output_zip_path)?;
            progress("complete", "ZIP file created successfully!", total, total);
            Ok(())
        });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Writes the merged ZIP to `target` and returns the number of progress steps.
/// Both archives are closed on return, which Windows needs before the rename.
fn write_zip_with_overrides(
    original_zip_path: &Path,
    added_files: &[PathBuf],
    target: &Path,
    progress: &impl Fn(&str, &str, usize, usize),
) -> Result<usize> {
    let mut original = ZipArchive::new(BufReader::new(fs::File::open(original_zip_path)?))?;
    // CurseForge names its overrides folder in the manifest; anything else uses `overrides`
    let overrides = match original.by_name("manifest.json") {
        Ok(mut entry) => {
            let mut manifest = String::new();
            std::io::Read::read_to_string(&mut entry, &mut manifest)?;
            crate::modpack::layout::declared_overrides(&manifest)
        }
        Err(_) => "overrides".to_owned(),
    };
    // Keyed by path inside the ZIP: a repeated name keeps the last file
    let mut additions = std::collections::BTreeMap::new();
    for path in added_files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("Invalid file name: {:?}", path))?;
        if let Some(folder) = override_folder(path) {
            additions.insert(format!("{}/{}/{}", overrides, folder, name), path);
        }
    }

    let mut output = ZipWriter::new(BufWriter::new(fs::File::create(target)?));

    let entries = original.len();
    let total = entries + additions.len() + 1; // +1 for finalization

    for i in 0..entries {
        let entry = original.by_index_raw(i)?;
        if !additions.contains_key(entry.name()?.as_ref()) {
            output.raw_copy_file(entry)?;
        }
        if i % 10 == 0 || i + 1 == entries {
            progress("copying", &format!("Copying files... ({}/{})", i + 1, entries), i + 1, total);
        }
    }

    for (idx, (zip_path, path)) in additions.iter().enumerate() {
        progress("adding", &format!("Adding {}", zip_path), entries + idx + 1, total);
        // A file that cannot be read fails the whole ZIP: never produce one without it
        let mut file = fs::File::open(path)?;
        // Stored: jars and resource packs are already compressed
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(file.metadata()?.len() >= u64::from(u32::MAX));
        output.start_file(zip_path.as_str(), options)?;
        std::io::copy(&mut file, &mut output)?;
    }

    progress("finalizing", "Finalizing ZIP file...", total - 1, total);
    output.finish()?.flush()?;
    Ok(total)
}

/// Save modpack image (logo or banner) to cache
pub async fn save_modpack_image(
    modpack_id: &str,
    image_type: &str, // "logo" or "banner"
    image_data: Vec<u8>,
    file_name: &str,
) -> Result<()> {
    let launcher_dir = get_launcher_data_dir()?;
    let modpack_images_dir = launcher_dir
        .join("meta")
        .join("modpacks")
        .join(modpack_id)
        .join("images");

    // Ensure images directory exists
    tokio::fs::create_dir_all(&modpack_images_dir).await?;

    // Delete previous images of this type (e.g., logo_*.png or banner_*.jpeg)
    if let Ok(mut entries) = tokio::fs::read_dir(&modpack_images_dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if let Some(file_name_str) = path.file_name().and_then(|n| n.to_str()) {
                if file_name_str.starts_with(&format!("{}_", image_type)) {
                    let _ = tokio::fs::remove_file(&path).await;
                    println!("🗑️  Deleted old {} image: {:?}", image_type, file_name_str);
                }
            }
        }
    }

    // Save image with provided filename (includes random ID)
    let image_path = modpack_images_dir.join(file_name);
    tokio::fs::write(&image_path, image_data).await?;
    println!("💾 Saved {} image: {}", image_type, file_name);

    // Update modpack metadata JSON with new image path
    let meta_dir = launcher_dir.join("meta").join("modpacks");
    let metadata_path = meta_dir.join(format!("{}.json", modpack_id));

    if metadata_path.exists() {
        if let Ok(content) = tokio::fs::read_to_string(&metadata_path).await {
            if let Ok(mut metadata) = serde_json::from_str::<serde_json::Value>(&content) {
                // Create relative path for storage (will be resolved at runtime)
                let relative_path = format!("meta/modpacks/{}/images/{}", modpack_id, file_name);

                if image_type == "logo" {
                    metadata["logo"] = serde_json::Value::String(relative_path);
                } else if image_type == "banner" {
                    metadata["backgroundImage"] = serde_json::Value::String(relative_path);
                }

                let updated_json = serde_json::to_string_pretty(&metadata)?;
                tokio::fs::write(&metadata_path, updated_json).await?;
                println!("✅ Updated cache JSON for {} image for modpack {}", image_type, modpack_id);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod instance_dir_tests {
    use super::get_instance_dir;

    #[test]
    fn rejects_ids_that_are_paths() {
        for id in [r"..\x", "../x", "C:x", "a/b", ".hidden", ""] {
            assert!(get_instance_dir(id).is_err(), "{id:?} was accepted");
        }
    }

    // Only the check itself: resolving a good id would read the real launcher folder
    #[test]
    fn accepts_catalog_and_imported_ids() {
        for id in ["0b9e6a52-5f0e-4f0a-9d3c-1c2b3a4d5e6f", "imported_My_Pack-1_20"] {
            assert!(crate::validate_modpack_id(id).is_ok(), "{id:?} was rejected");
        }
    }
}

#[cfg(test)]
mod overrides_zip_tests {
    use super::create_modpack_with_overrides;
    use std::fs;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipArchive, ZipWriter};

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-overrides-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn original_zip(path: &Path) {
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.add_directory("overrides/config", deflated).unwrap();
        for (name, body) in [("manifest.json", "{}".repeat(200)), ("overrides/mods/a.jar", "old".to_string())] {
            zip.start_file(name, deflated).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn read(zip: &Path, name: &str) -> String {
        let mut archive = ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
        let mut body = String::new();
        archive.by_name(name).unwrap().read_to_string(&mut body).unwrap();
        body
    }

    fn file(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn adds_and_replaces_files_and_keeps_the_rest_as_it_was() {
        let dir = test_dir("merge");
        let (original, output) = (dir.join("pack.zip"), dir.join("out.zip"));
        original_zip(&original);
        let added = [file(&dir, "a.jar", "new"), file(&dir, "b.zip", "textures"), file(&dir, "notes.txt", "x")];

        create_modpack_with_overrides(&original, &added, &output, |_, _, _, _| {}).unwrap();

        assert_eq!(read(&output, "manifest.json"), "{}".repeat(200));
        assert_eq!(read(&output, "overrides/mods/a.jar"), "new");
        assert_eq!(read(&output, "overrides/resourcepacks/b.zip"), "textures");
        let mut archive = ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
        assert_eq!(archive.len(), 4);
        assert!(archive.by_name("overrides/config/").unwrap().is_dir());
        assert_eq!(archive.by_name("manifest.json").unwrap().compression(), CompressionMethod::Deflated);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_output_can_be_the_original_file() {
        let dir = test_dir("same");
        let original = dir.join("pack.zip");
        original_zip(&original);

        create_modpack_with_overrides(&original, &[file(&dir, "c.jar", "c")], &original, |_, _, _, _| {}).unwrap();

        assert_eq!(read(&original, "overrides/mods/a.jar"), "old");
        assert_eq!(read(&original, "overrides/mods/c.jar"), "c");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_fails_without_leaving_a_zip() {
        let dir = test_dir("missing");
        let (original, output) = (dir.join("pack.zip"), dir.join("out.zip"));
        original_zip(&original);

        assert!(create_modpack_with_overrides(&original, &[dir.join("gone.jar")], &output, |_, _, _, _| {}).is_err());

        assert!(!output.exists());
        assert!(!dir.join("out.zip.partial").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
