//! Parallel download system inspired by Modrinth App
//! This module bypasses Lyceris' slow sequential downloads and implements
//! truly parallel downloads for assets, libraries, Java runtime, and client.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::collections::HashMap;
use std::env::consts::{ARCH, OS};

use anyhow::{Result, anyhow};
use futures::{stream, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::sync::Semaphore;

// ============================================================================
// CONFIGURATION
// ============================================================================

/// Configuration for parallel downloads
pub struct DownloadConfig {
    /// Maximum number of concurrent downloads (default: 10, same as Modrinth)
    pub max_concurrent_downloads: usize,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            max_concurrent_downloads: 10,
        }
    }
}

// ============================================================================
// JSON STRUCTURES (compatible with Lyceris/Mojang API)
// ============================================================================

#[derive(Serialize, Deserialize, Debug)]
pub struct VersionManifest {
    pub versions: Vec<VersionEntry>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct VersionEntry {
    pub id: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub asset_index: AssetIndexInfo,
    pub assets: String,
    pub downloads: VersionDownloads,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub java_version: Option<JavaVersionInfo>,
    pub libraries: Vec<Library>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexInfo {
    pub id: String,
    pub sha1: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct VersionDownloads {
    pub client: DownloadArtifact,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DownloadArtifact {
    pub sha1: String,
    pub size: i64,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersionInfo {
    #[serde(default = "default_java_component")]
    pub component: String,
    #[serde(default)]
    pub major_version: i64,
}

fn default_java_component() -> String {
    "jre-legacy".to_string()
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Library {
    pub downloads: Option<LibraryDownloads>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<Rule>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub natives: Option<HashMap<String, String>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct LibraryDownloads {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact: Option<DownloadArtifact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classifiers: Option<HashMap<String, DownloadArtifact>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Rule {
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<OsRule>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct OsRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AssetIndex {
    pub objects: HashMap<String, AssetObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#virtual: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_to_resources: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

// Java manifest structures
pub type JavaManifest = HashMap<String, HashMap<String, Vec<JavaGamecore>>>;

#[derive(Serialize, Deserialize, Debug)]
pub struct JavaGamecore {
    pub manifest: JavaFileMapInfo,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct JavaFileMapInfo {
    pub sha1: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct JavaFileManifest {
    pub files: HashMap<String, JavaFile>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct JavaFile {
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloads: Option<JavaDownloads>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct JavaDownloads {
    pub raw: JavaFileMapInfo,
}

// ============================================================================
// DOWNLOAD FILE REPRESENTATION
// ============================================================================

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct DownloadFile {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub file_type: FileType,
}

#[derive(Clone, Debug)]
pub enum FileType {
    Asset,
    Library,
    Java,
    Client,
}

impl std::fmt::Display for FileType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileType::Asset => write!(f, "Asset"),
            FileType::Library => write!(f, "Library"),
            FileType::Java => write!(f, "Java"),
            FileType::Client => write!(f, "Client"),
        }
    }
}

// ============================================================================
// PROGRESS TRACKING
// ============================================================================

pub struct ProgressTracker {
    pub total_files: AtomicU64,
    pub completed_files: AtomicU64,
    pub current_category: std::sync::Mutex<String>,
}

impl ProgressTracker {
    pub fn new() -> Self {
        Self {
            total_files: AtomicU64::new(0),
            completed_files: AtomicU64::new(0),
            current_category: std::sync::Mutex::new(String::new()),
        }
    }

    pub fn set_total(&self, total: u64) {
        self.total_files.store(total, Ordering::SeqCst);
        self.completed_files.store(0, Ordering::SeqCst);
    }

    pub fn increment(&self) -> (u64, u64) {
        let completed = self.completed_files.fetch_add(1, Ordering::SeqCst) + 1;
        let total = self.total_files.load(Ordering::SeqCst);
        (completed, total)
    }

    pub fn set_category(&self, category: &str) {
        if let Ok(mut cat) = self.current_category.lock() {
            *cat = category.to_string();
        }
    }

    #[allow(dead_code)]
    pub fn get_percentage(&self) -> f32 {
        let completed = self.completed_files.load(Ordering::SeqCst);
        let total = self.total_files.load(Ordering::SeqCst);
        if total == 0 {
            0.0
        } else {
            (completed as f64 / total as f64 * 100.0) as f32
        }
    }
}

// ============================================================================
// CORE DOWNLOAD FUNCTIONS
// ============================================================================

const VERSION_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const JAVA_MANIFEST_URL: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";

/// Main entry point for parallel Minecraft installation
pub async fn install_minecraft_parallel<F>(
    version: &str,
    game_dir: &Path,
    java_dir: &Path,
    emit_progress: F,
    config: DownloadConfig,
) -> Result<VersionMeta>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    // Idle timeout, not a total one: a total 30s cap made every large file (Java runtime,
    // client jar) fail on slow connections even while bytes were still arriving.
    let client = Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        .build()?;

    let download_semaphore = Arc::new(Semaphore::new(config.max_concurrent_downloads.max(1)));

    // Emit initial progress
    emit_progress("progress.fetchingVersionManifest".to_string(), 0.0, "fetching".to_string());

    // 1. Fetch version manifest
    println!("📥 Fetching version manifest...");
    let manifest: VersionManifest = get_json_with_retry(&client, VERSION_MANIFEST_URL).await?;

    let version_entry = manifest.versions.iter()
        .find(|v| v.id == version)
        .ok_or_else(|| anyhow!("Version {} not found", version))?;

    // 2. Fetch version metadata
    println!("📥 Fetching version metadata for {}...", version);
    emit_progress("progress.fetchingVersionMeta".to_string(), 2.0, "fetching".to_string());
    let version_meta: VersionMeta = get_json_with_retry(&client, &version_entry.url).await?;

    // 3. Fetch asset index
    println!("📥 Fetching asset index...");
    emit_progress("progress.fetchingAssetIndex".to_string(), 4.0, "fetching".to_string());
    let asset_index: AssetIndex = get_json_with_retry(&client, &version_meta.asset_index.url).await?;

    // Save asset index to disk
    let indexes_dir = game_dir.join("assets").join("indexes");
    fs::create_dir_all(&indexes_dir).await?;
    let asset_index_path = indexes_dir.join(format!("{}.json", version_meta.asset_index.id));
    let asset_index_json = serde_json::to_string_pretty(&asset_index)?;
    fs::write(&asset_index_path, asset_index_json).await?;

    // 4. Fetch Java manifest
    println!("📥 Fetching Java manifest...");
    emit_progress("progress.fetchingJavaManifest".to_string(), 6.0, "fetching".to_string());
    let java_manifest: JavaManifest = get_json_with_retry(&client, JAVA_MANIFEST_URL).await?;

    let java_version = version_meta.java_version.as_ref()
        .map(|j| j.component.clone())
        .unwrap_or_else(|| "jre-legacy".to_string());
    
    let java_files_manifest = get_java_file_manifest(&client, &java_manifest, &java_version).await?;

    // 5. Build download lists
    println!("📦 Building download lists...");
    emit_progress("progress.buildingDownloadLists".to_string(), 8.0, "preparing".to_string());

    let assets_dir = game_dir.join("assets").join("objects");
    let libraries_dir = game_dir.join("libraries");
    let versions_dir = game_dir.join("versions").join(version);
    let runtime_dir = java_dir.join(&java_version);

    // Create directories
    tokio::try_join!(
        fs::create_dir_all(&assets_dir),
        fs::create_dir_all(&libraries_dir),
        fs::create_dir_all(&versions_dir),
        fs::create_dir_all(&runtime_dir),
    )?;

    // Build file lists
    let asset_files = build_asset_list(&asset_index, &assets_dir);
    let library_files = build_library_list(&version_meta.libraries, &libraries_dir);
    let java_files = build_java_list(&java_files_manifest, &runtime_dir);
    let client_file = build_client_file(&version_meta, &versions_dir, version);

    // Filter to only files that need downloading
    let asset_files = filter_existing_files(asset_files).await;
    let library_files = filter_existing_files(library_files).await;
    let java_files = filter_existing_files(java_files).await;
    let client_file = filter_existing_files(client_file).await;

    let total_files = asset_files.len() + library_files.len() + java_files.len() + client_file.len();
    println!("📊 Files to download: {} assets, {} libraries, {} java files, {} client",
        asset_files.len(), library_files.len(), java_files.len(), client_file.len());

    if total_files == 0 {
        println!("✅ All files already downloaded!");
        emit_progress("progress.allFilesReady".to_string(), 100.0, "complete".to_string());
        return Ok(version_meta);
    }

    // 6. Download all files in parallel categories (like Modrinth does!)
    let progress = Arc::new(ProgressTracker::new());
    progress.set_total(total_files as u64);

    emit_progress("progress.downloadingFiles".to_string(), 10.0, "downloading".to_string());

    // Download all categories in parallel using tokio::try_join!
    // This is the key optimization from Modrinth!
    let (assets_result, libraries_result, java_result, client_result) = tokio::join!(
        download_with_final_pass(
            asset_files,
            download_semaphore.clone(),
            progress.clone(),
            emit_progress.clone(),
            "Assets".to_string(),
        ),
        download_with_final_pass(
            library_files,
            download_semaphore.clone(),
            progress.clone(),
            emit_progress.clone(),
            "Libraries".to_string(),
        ),
        download_with_final_pass(
            java_files,
            download_semaphore.clone(),
            progress.clone(),
            emit_progress.clone(),
            "Java Runtime".to_string(),
        ),
        download_with_final_pass(
            client_file,
            download_semaphore.clone(),
            progress.clone(),
            emit_progress.clone(),
            "Client".to_string(),
        ),
    );

    // Check results
    assets_result?;
    libraries_result?;
    java_result?;
    client_result?;

    // Java's own downloads don't carry file permissions: without this, `java` can't run on Linux/macOS
    mark_java_executables(&java_files_manifest, &runtime_dir);

    println!("✅ All downloads complete!");
    emit_progress("progress.downloadComplete".to_string(), 100.0, "complete".to_string());

    Ok(version_meta)
}

/// A file that could not be downloaded, with the reason
struct FailedFile {
    file: DownloadFile,
    error: anyhow::Error,
}

fn is_disk_error(error: &anyhow::Error) -> bool {
    error.to_string().contains("DISK_WRITE_ERROR")
}

/// Whether the failure may go away on its own (network cut, overloaded server, silence)
fn is_retryable(error: &anyhow::Error) -> bool {
    let text = error.to_string();
    crate::utils::net::is_network_error_message(&text) || text.starts_with(crate::utils::downloader::IDLE_BUDGET_MESSAGE)
}

/// Download `files`, and give the ones lost to the network one more try at the end, once the
/// connection has usually come back. Fails (so Minecraft is not marked as installed) if any file
/// is still missing, with a message that sounds like a network problem only when all of them are.
async fn download_with_final_pass<F>(
    files: Vec<DownloadFile>,
    download_semaphore: Arc<Semaphore>,
    progress: Arc<ProgressTracker>,
    emit_progress: F,
    category: String,
) -> Result<()>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    let failed = download_files_parallel(files, download_semaphore.clone(), progress.clone(), emit_progress.clone(), category.clone()).await;
    if failed.is_empty() {
        return Ok(());
    }

    // The disk is not going to get better by asking again
    if let Some(disk) = failed.iter().find(|f| is_disk_error(&f.error)) {
        return Err(anyhow!("{}", disk.error));
    }

    let (retryable, mut still_failed): (Vec<FailedFile>, Vec<FailedFile>) =
        failed.into_iter().partition(|f| is_retryable(&f.error));
    if !retryable.is_empty() {
        println!("🔁 Retrying {} {} file(s) that failed because of the network...", retryable.len(), category);
        tokio::time::sleep(crate::utils::downloader::FINAL_PASS_WAIT).await;
        let files: Vec<DownloadFile> = retryable.into_iter().map(|f| f.file).collect();
        let again = download_files_parallel(files, download_semaphore, progress, emit_progress, category.clone()).await;
        if let Some(disk) = again.iter().find(|f| is_disk_error(&f.error)) {
            return Err(anyhow!("{}", disk.error));
        }
        still_failed.extend(again);
    }

    if still_failed.is_empty() {
        return Ok(());
    }
    let count = still_failed.len();
    Err(match still_failed.iter().find(|f| !is_retryable(&f.error)) {
        Some(real) => anyhow!("Could not download {} {} file(s). First error: {}", count, category, real.error),
        None => anyhow!("Network error: {} {} file(s) could not be downloaded ({})", count, category, still_failed[0].error),
    })
}

/// Download files in parallel with semaphore-controlled concurrency, returning the ones that
/// failed (every file is attempted unless the disk fails).
///
/// Each file goes through the shared downloader: written to `<name>.part`, resumed with
/// `Range` after a cut, renamed only when complete, and given up after `IDLE_BUDGET` without
/// data. (It used to be held whole in memory and written straight to its final path, so a cut
/// left a truncated library or asset behind.)
async fn download_files_parallel<F>(
    files: Vec<DownloadFile>,
    download_semaphore: Arc<Semaphore>,
    progress: Arc<ProgressTracker>,
    emit_progress: F,
    category: String,
) -> Vec<FailedFile>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    if files.is_empty() {
        return Vec::new();
    }

    progress.set_category(&category);
    println!("📥 Downloading {} {} files...", files.len(), category);

    // Set when the disk (not the network) failed: retrying or trying the rest cannot help
    let disk_failed = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let results: Vec<std::result::Result<(), FailedFile>> = stream::iter(files)
        .map(|file| {
            let download_sem = download_semaphore.clone();
            let progress = progress.clone();
            let emit = emit_progress.clone();
            let cat = category.clone();
            let disk_failed = disk_failed.clone();

            async move {
                // Acquire download permit
                let _download_permit = match download_sem.acquire().await {
                    Ok(permit) => permit,
                    Err(e) => return Err(FailedFile { file, error: anyhow!("Semaphore error: {}", e) }),
                };

                if disk_failed.load(Ordering::SeqCst) {
                    let error = anyhow!("Skipped {}: an earlier file could not be written to disk", file.path.display());
                    return Err(FailedFile { file, error });
                }

                if let Err(error) = download_and_verify(&file).await {
                    if is_disk_error(&error) {
                        disk_failed.store(true, Ordering::SeqCst);
                    }
                    return Err(FailedFile { file, error });
                }

                // Update progress
                let (completed, total) = progress.increment();
                let percentage = (completed as f64 / total as f64 * 100.0) as f32;
                
                // Map percentage from 10-100 (since we start at 10% after manifest fetches)
                let mapped_percentage = 10.0 + (percentage * 0.9);
                
                emit(
                    format!("progress.downloading|{}|{}/{}", cat, completed, total),
                    mapped_percentage,
                    "downloading".to_string(),
                );

                Ok(())
            }
        })
        .buffer_unordered(50) // Allow up to 50 concurrent tasks (controlled by semaphore)
        .collect()
        .await;

    results.into_iter().filter_map(|r| r.err()).collect()
}

/// Rounds of download + SHA1 check before a file is declared corrupt
const HASH_ROUNDS: u32 = 2;

/// Download one file to its final path and check its SHA1 (when known). The downloader already
/// retries cuts and server hiccups; this adds the check of the content, which it knows nothing
/// about, and one fresh download when it does not match.
async fn download_and_verify(file: &DownloadFile) -> Result<()> {
    let urls = [file.url.clone()];
    let mut round: u32 = 0;
    loop {
        round += 1;
        // The clock starts here, once the file has its turn, not while it waited in the queue
        let activity = crate::utils::downloader::Activity::new();
        crate::utils::downloader::download_file_budgeted(&urls, &file.path, &activity).await?;

        let Some(expected) = file.sha1.clone() else { return Ok(()) };
        let path = file.path.clone();
        let actual = tokio::task::spawn_blocking(move || lyceris::util::hash::calculate_sha1(&path))
            .await
            .map_err(|e| anyhow!("Hash task failed: {}", e))?
            .map_err(|e| anyhow!("Could not read {} to check it: {}", file.path.display(), e))?;
        if actual.eq_ignore_ascii_case(&expected) {
            return Ok(());
        }

        // Never leave a corrupt file where the game will load it
        let _ = tokio::fs::remove_file(&file.path).await;
        if round >= HASH_ROUNDS {
            return Err(anyhow!("SHA1 mismatch for {}: expected {}, got {}", file.path.display(), expected, actual));
        }
        println!("⚠️ SHA1 mismatch for {} (attempt {}/{}), downloading again...", file.path.display(), round, HASH_ROUNDS);
        tokio::time::sleep(crate::utils::downloader::HASH_RETRY_WAIT).await;
    }
}

// ============================================================================
// HELPER FUNCTIONS
// ============================================================================

/// Attempts for each metadata document (version manifest, asset index...)
const JSON_ATTEMPTS: u32 = 3;

/// GET a JSON document, asking again when the network or the server hiccups (cut connection,
/// timeout, 429/5xx, body cut short). A 404 or a malformed document is not retried.
/// Without this, one flaky request among the first four aborted the whole install.
async fn get_json_with_retry<T: serde::de::DeserializeOwned>(client: &Client, url: &str) -> Result<T> {
    let mut attempt: u32 = 0;
    loop {
        attempt += 1;
        let outcome: Result<T> = async {
            let response = client.get(url).send().await
                .map_err(|e| anyhow!("Download failed for {}: {}", url, crate::utils::net::error_chain(&e)))?;
            let status = response.status();
            if !status.is_success() {
                return Err(anyhow!("HTTP {} for {}", status, url));
            }
            let bytes = response.bytes().await
                .map_err(|e| anyhow!("Failed to read bytes from {}: {}", url, crate::utils::net::error_chain(&e)))?;
            serde_json::from_slice(&bytes).map_err(|e| anyhow!("Invalid JSON from {}: {}", url, e))
        }
        .await;

        match outcome {
            Ok(value) => return Ok(value),
            Err(e) if attempt < JSON_ATTEMPTS && crate::utils::net::is_network_error_message(&e.to_string()) => {
                let wait = crate::utils::downloader::jittered_backoff(attempt - 1);
                println!("⚠️ {} (attempt {}/{}), retrying in {:?}...", e, attempt, JSON_ATTEMPTS, wait);
                tokio::time::sleep(wait).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// SHA1 of in-memory bytes (the tests build expected hashes with it)
#[cfg(test)]
fn calculate_sha1(bytes: &[u8]) -> String {
    use sha1::{Sha1, Digest};
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Get Java file manifest for the specified version
async fn get_java_file_manifest(
    client: &Client,
    manifest: &JavaManifest,
    java_version: &str,
) -> Result<JavaFileManifest> {
    // Build OS key based on what Mojang's Java manifest uses
    // Keys: "linux", "linux-i386", "mac-os", "mac-os-arm64", "windows-x64", "windows-x86", "windows-arm64"
    let full_os_key = match (OS, ARCH) {
        ("macos", "aarch64") => "mac-os-arm64".to_string(),
        ("macos", _) => "mac-os".to_string(),
        ("linux", "x86") => "linux-i386".to_string(),
        ("linux", _) => "linux".to_string(),
        ("windows", "x86_64") => "windows-x64".to_string(),
        ("windows", "x86") => "windows-x86".to_string(),
        ("windows", "aarch64") => "windows-arm64".to_string(),
        _ => return Err(anyhow!("Unsupported OS/Arch combination: {} / {}", OS, ARCH)),
    };
    
    // For fallback, try the base OS key (without architecture suffix)
    let os_key = match OS {
        "macos" => "mac-os",
        "linux" => "linux",
        "windows" => "windows-x64", // Default Windows fallback to x64
        _ => &full_os_key,
    };
    
    let java_entries = manifest.get(&full_os_key)
        .or_else(|| manifest.get(os_key))
        .ok_or_else(|| anyhow!("No Java runtime for OS: {}", full_os_key))?;

    let java_entry = java_entries.get(java_version)
        .or_else(|| java_entries.get("jre-legacy"))
        .ok_or_else(|| anyhow!("No Java version: {}", java_version))?;

    let gamecore = java_entry.first()
        .ok_or_else(|| anyhow!("Empty Java gamecore list"))?;

    let file_manifest: JavaFileManifest = get_json_with_retry(client, &gamecore.manifest.url).await?;

    Ok(file_manifest)
}

/// Build list of asset files to download
fn build_asset_list(index: &AssetIndex, assets_dir: &Path) -> Vec<DownloadFile> {
    index.objects.values()
        .map(|asset| {
            let hash = &asset.hash;
            let sub_hash = &hash[..2];
            DownloadFile {
                url: format!("{}/{}/{}", RESOURCES_URL, sub_hash, hash),
                path: assets_dir.join(sub_hash).join(hash),
                sha1: Some(hash.clone()),
                file_type: FileType::Asset,
            }
        })
        .collect()
}

/// Build list of library files to download
fn build_library_list(libraries: &[Library], libraries_dir: &Path) -> Vec<DownloadFile> {
    libraries.iter()
        .filter(|lib| should_download_library(lib))
        .filter_map(|lib| {
            if let Some(downloads) = &lib.downloads {
                if let Some(artifact) = &downloads.artifact {
                    if let Some(path) = &artifact.path {
                        return Some(DownloadFile {
                            url: artifact.url.clone(),
                            path: libraries_dir.join(path.replace("/", std::path::MAIN_SEPARATOR_STR)),
                            sha1: Some(artifact.sha1.clone()),
                            file_type: FileType::Library,
                        });
                    }
                }
            }
            None
        })
        .collect()
}

/// Check if library should be downloaded based on rules
fn should_download_library(lib: &Library) -> bool {
    let Some(rules) = &lib.rules else {
        return true; // No rules = always download
    };

    let current_os = match OS {
        "macos" => "osx",
        "linux" => "linux",
        "windows" => "windows",
        _ => return true,
    };

    let mut dominated_val = false;

    for rule in rules {
        let dominated = match &rule.os {
            Some(os) => {
                if let Some(name) = &os.name {
                    name == current_os
                } else {
                    true
                }
            },
            None => true,
        };

        if dominated {
            dominated_val = rule.action == "allow";
        }
    }

    dominated_val
}

/// Build list of Java files to download
fn build_java_list(manifest: &JavaFileManifest, runtime_dir: &Path) -> Vec<DownloadFile> {
    manifest.files.iter()
        .filter_map(|(name, file)| {
            if file.r#type != "file" {
                return None;
            }
            let downloads = file.downloads.as_ref()?;
            Some(DownloadFile {
                url: downloads.raw.url.clone(),
                path: runtime_dir.join(name.replace("/", std::path::MAIN_SEPARATOR_STR)),
                sha1: Some(downloads.raw.sha1.clone()),
                file_type: FileType::Java,
            })
        })
        .collect()
}

/// Give the Java runtime files marked "executable" in Mojang's manifest the exec permission
#[cfg(unix)]
fn mark_java_executables(manifest: &JavaFileManifest, runtime_dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for (name, file) in &manifest.files {
        if file.r#type == "file" && file.executable == Some(true) {
            let path = runtime_dir.join(name);
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut perms = meta.permissions();
                perms.set_mode(perms.mode() | 0o755);
                if let Err(e) = std::fs::set_permissions(&path, perms) {
                    println!("⚠️ Could not make {} executable: {}", path.display(), e);
                }
            }
        }
    }
}

#[cfg(not(unix))]
fn mark_java_executables(_manifest: &JavaFileManifest, _runtime_dir: &Path) {}

/// Build client file entry
fn build_client_file(meta: &VersionMeta, versions_dir: &Path, version: &str) -> Vec<DownloadFile> {
    vec![DownloadFile {
        url: meta.downloads.client.url.clone(),
        path: versions_dir.join(format!("{}.jar", version)),
        sha1: Some(meta.downloads.client.sha1.clone()),
        file_type: FileType::Client,
    }]
}

/// Whether a file still has to be downloaded: it is missing, or its content does not match
/// the expected SHA1 (a file with no hash to check counts as present)
fn needs_download(file: &DownloadFile) -> bool {
    if !file.path.exists() {
        return true;
    }
    match &file.sha1 {
        // Streamed from disk in blocks, not read whole into memory
        Some(expected) => !lyceris::util::hash::calculate_sha1(&file.path)
            .map(|actual| actual.eq_ignore_ascii_case(expected))
            .unwrap_or(false),
        None => false,
    }
}

/// Filter out files that already exist with correct hash.
///
/// Thousands of assets are checked on every install and on every retry, so the hashing runs on
/// all cores (off the async threads) instead of one file after another. Order is kept, and the
/// check is still a full SHA1 of every file: size alone would accept a corrupt file.
async fn filter_existing_files(files: Vec<DownloadFile>) -> Vec<DownloadFile> {
    use rayon::prelude::*;
    match tokio::task::spawn_blocking(move || files.into_par_iter().filter(needs_download).collect::<Vec<_>>()).await {
        Ok(to_download) => to_download,
        // The scan panicked: do not hide it behind "nothing to download"
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_server::{spawn, Response};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-parallel-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(url: String, path: PathBuf, content: &[u8]) -> DownloadFile {
        DownloadFile { url, path, sha1: Some(calculate_sha1(content)), file_type: FileType::Library }
    }

    async fn run(files: Vec<DownloadFile>, concurrency: usize) -> Result<()> {
        let progress = Arc::new(ProgressTracker::new());
        progress.set_total(files.len() as u64);
        download_with_final_pass(files, Arc::new(Semaphore::new(concurrency)), progress, |_, _, _| {}, "Test".to_string()).await
    }

    fn dl(path: PathBuf, sha1: Option<String>) -> DownloadFile {
        DownloadFile { url: "http://unused.invalid/x".into(), path, sha1, file_type: FileType::Asset }
    }

    #[tokio::test]
    async fn only_missing_or_corrupt_files_are_listed_for_download() {
        let dir = temp_dir("scan");
        let good = dir.join("good");
        let bad = dir.join("bad");
        let unchecked = dir.join("unchecked");
        std::fs::write(&good, b"good-content").unwrap();
        std::fs::write(&bad, b"corrupted").unwrap();
        std::fs::write(&unchecked, b"whatever").unwrap();

        let todo = filter_existing_files(vec![
            dl(good.clone(), Some(calculate_sha1(b"good-content").to_uppercase())),
            dl(bad.clone(), Some(calculate_sha1(b"good-content"))),
            dl(dir.join("missing"), Some(calculate_sha1(b"x"))),
            dl(unchecked.clone(), None),
        ])
        .await;

        let names: Vec<_> = todo.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["bad", "missing"], "order is kept; a file with no hash to check counts as present");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Timing, not a pass/fail check: `cargo test bench_scan -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn bench_scan_of_3000_existing_files() {
        let dir = temp_dir("bench-scan");
        let content = vec![7u8; 100 * 1024];
        let sha1 = calculate_sha1(&content);
        let files: Vec<DownloadFile> = (0..3000)
            .map(|i| {
                let path = dir.join(format!("{:04}", i));
                std::fs::write(&path, &content).unwrap();
                dl(path, Some(sha1.clone()))
            })
            .collect();

        let started = std::time::Instant::now();
        let todo = filter_existing_files(files).await;
        println!("BENCH scan 3000 files x 100 KB: {:?} ({} to download)", started.elapsed(), todo.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cut_file_is_resumed_with_range_and_lands_complete() {
        let body: Vec<u8> = (0..200u8).collect();
        let server = spawn({
            let body = body.clone();
            move |req| match req.range_start() {
                Some(start) => Response::Partial { body: body.clone(), start },
                None => Response::Cut { declared: body.len(), sent: body[..80].to_vec() },
            }
        })
        .await;
        let dir = temp_dir("resume");
        let target = dir.join("libraries").join("a.jar");

        run(vec![file(server.url("/a.jar"), target.clone(), &body)], 2).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert!(!crate::utils::downloader::part_path_for(&target).exists());
        assert_eq!(server.stats.ranges.lock().unwrap().clone(), vec![None, Some("bytes=80-".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_leftover_part_file_is_continued_not_restarted() {
        let body: Vec<u8> = (0..200u8).collect();
        let server = spawn({
            let body = body.clone();
            move |req| match req.range_start() {
                Some(start) => Response::Partial { body: body.clone(), start },
                None => Response::Ok(body.clone()),
            }
        })
        .await;
        let dir = temp_dir("stale-part");
        let target = dir.join("a.jar");
        std::fs::write(crate::utils::downloader::part_path_for(&target), &body[..50]).unwrap();

        run(vec![file(server.url("/a.jar"), target.clone(), &body)], 1).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert_eq!(server.stats.ranges.lock().unwrap().clone(), vec![Some("bytes=50-".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_file_with_the_wrong_hash_never_stays_where_the_game_loads_it() {
        let server = spawn(|_| Response::Ok(b"corrupt-bytes".to_vec())).await;
        let dir = temp_dir("bad-hash");
        let target = dir.join("a.jar");

        let err = run(vec![file(server.url("/a.jar"), target.clone(), b"the-real-content")], 1).await.unwrap_err().to_string();

        assert!(err.contains("SHA1 mismatch"), "{}", err);
        assert!(!crate::utils::net::is_network_error_message(&err), "a bad hash is not a network problem: {}", err);
        assert!(!target.exists(), "the corrupt file must be deleted");
        assert!(!crate::utils::downloader::part_path_for(&target).exists());
        assert_eq!(server.requests(), HASH_ROUNDS as usize, "one fresh download, then give up");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn an_empty_file_is_a_valid_download() {
        let server = spawn(|_| Response::Ok(Vec::new())).await;
        let dir = temp_dir("empty");
        let target = dir.join("empty.txt");

        run(vec![file(server.url("/empty.txt"), target.clone(), b"")], 1).await.unwrap();

        assert!(target.exists());
        assert_eq!(std::fs::metadata(&target).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_disk_error_stops_the_rest_instead_of_trying_thousands_of_files() {
        let server = spawn(|_| Response::Ok(b"data".to_vec())).await;
        let dir = temp_dir("disk-error");
        // A non-empty folder where the first file must go: renaming onto it fails, like a
        // locked file or a full disk would
        let blocked = dir.join("blocked.jar");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        let files = vec![
            file(server.url("/1"), blocked, b"data"),
            file(server.url("/2"), dir.join("b.jar"), b"data"),
            file(server.url("/3"), dir.join("c.jar"), b"data"),
        ];

        let err = run(files, 1).await.unwrap_err().to_string();

        assert!(err.contains("DISK_WRITE_ERROR"), "the real cause must be reported: {}", err);
        assert_eq!(server.requests(), 1, "the other files must not even be requested");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn files_lost_to_the_network_are_retried_at_the_end_and_the_install_goes_on() {
        let body = b"library-bytes".to_vec();
        let hits = Arc::new(std::sync::Mutex::new(std::collections::HashMap::<String, usize>::new()));
        // /flaky is cut for the 4 attempts of the first pass, then the connection is back
        let server = spawn({
            let (body, hits) = (body.clone(), hits.clone());
            move |req| {
                let n = {
                    let mut hits = hits.lock().unwrap();
                    let n = hits.entry(req.path.clone()).or_insert(0);
                    *n += 1;
                    *n
                };
                if req.path == "/flaky" && n <= 4 {
                    Response::Cut { declared: body.len(), sent: body[..3].to_vec() }
                } else {
                    Response::Ok(body.clone())
                }
            }
        })
        .await;
        let dir = temp_dir("final-pass");
        let files = vec![
            file(server.url("/ok"), dir.join("ok.jar"), &body),
            file(server.url("/flaky"), dir.join("flaky.jar"), &body),
        ];

        run(files, 2).await.unwrap();

        assert_eq!(std::fs::read(dir.join("flaky.jar")).unwrap(), body);
        assert_eq!(std::fs::read(dir.join("ok.jar")).unwrap(), body);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_file_that_never_arrives_fails_the_install_with_a_network_message() {
        let server = spawn(|_| Response::Cut { declared: 10, sent: b"abc".to_vec() }).await;
        let dir = temp_dir("never");
        let files = vec![file(server.url("/a"), dir.join("a.jar"), b"0123456789")];

        let err = run(files, 1).await.unwrap_err().to_string();

        assert!(crate::utils::net::is_network_error_message(&err), "the caller must treat it as a network problem: {}", err);
        assert!(err.contains("1 Test file(s)"), "{}", err);
        assert!(!dir.join("a.jar").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_permanent_error_is_not_retried_and_does_not_look_like_a_network_problem() {
        let server = spawn(|req| {
            if req.path == "/gone" {
                Response::Status { code: 404, retry_after: None }
            } else {
                Response::Ok(b"fine".to_vec())
            }
        })
        .await;
        let dir = temp_dir("permanent");
        let files = vec![
            file(server.url("/gone"), dir.join("gone.jar"), b"fine"),
            file(server.url("/fine"), dir.join("fine.jar"), b"fine"),
        ];

        let err = run(files, 1).await.unwrap_err().to_string();

        assert!(!crate::utils::net::is_network_error_message(&err), "a 404 must not send the caller to wait for the network: {}", err);
        assert!(err.contains("HTTP 404"), "{}", err);
        assert_eq!(server.requests(), 2, "one request for the 404 (no final pass) and one for the good file");
        assert!(dir.join("fine.jar").exists(), "the other files are still downloaded");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn json_doc() -> Vec<u8> {
        br#"{"versions":[{"id":"1.20.1","url":"https://example.com/1.20.1.json"}]}"#.to_vec()
    }

    #[tokio::test]
    async fn metadata_survives_two_failed_requests() {
        let server = spawn(|req| {
            if req.index < 2 {
                Response::Status { code: 503, retry_after: None }
            } else {
                Response::Ok(json_doc())
            }
        })
        .await;

        let manifest: VersionManifest = get_json_with_retry(&Client::new(), &server.url("/manifest.json")).await.unwrap();

        assert_eq!(manifest.versions[0].id, "1.20.1");
        assert_eq!(server.requests(), 3);
    }

    #[tokio::test]
    async fn metadata_survives_a_cut_connection() {
        let doc = json_doc();
        let server = spawn({
            let doc = doc.clone();
            move |req| {
                if req.index == 0 {
                    Response::Cut { declared: doc.len(), sent: doc[..10].to_vec() }
                } else {
                    Response::Ok(doc.clone())
                }
            }
        })
        .await;

        let manifest: VersionManifest = get_json_with_retry(&Client::new(), &server.url("/manifest.json")).await.unwrap();

        assert_eq!(manifest.versions.len(), 1);
        assert_eq!(server.requests(), 2);
    }

    #[tokio::test]
    async fn metadata_gives_up_after_the_attempt_limit() {
        let server = spawn(|_| Response::Status { code: 503, retry_after: None }).await;

        let err = get_json_with_retry::<VersionManifest>(&Client::new(), &server.url("/m.json")).await.unwrap_err().to_string();

        assert_eq!(server.requests(), JSON_ATTEMPTS as usize);
        assert!(err.contains("HTTP 503"), "{}", err);
    }

    #[tokio::test]
    async fn a_missing_or_malformed_document_is_not_retried() {
        let missing = spawn(|_| Response::Status { code: 404, retry_after: None }).await;
        assert!(get_json_with_retry::<VersionManifest>(&Client::new(), &missing.url("/m.json")).await.is_err());
        assert_eq!(missing.requests(), 1);

        let garbage = spawn(|_| Response::Ok(b"<html>not json</html>".to_vec())).await;
        let err = get_json_with_retry::<VersionManifest>(&Client::new(), &garbage.url("/m.json")).await.unwrap_err().to_string();
        assert!(err.contains("Invalid JSON"), "{}", err);
        assert_eq!(garbage.requests(), 1);
    }
}
