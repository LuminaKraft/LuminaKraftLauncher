//! Optional Eclipse Temurin Java ("Use Eclipse Temurin Java" setting).
//!
//! Temurin lives in `meta/java_temurin/<component>/...` with the same layout Lyceris
//! expects for Mojang's runtimes, so using it only means pointing `runtime_dir` there.
//! Mojang's runtime keeps being installed in `java_versions` (Forge processors and the
//! fallback). The launch never waits: if Temurin is not ready, the game starts with
//! Mojang's Java and the download runs in the background.
//!
//! Everything is keyed by Mojang's `component` (`java-runtime-gamma`...), which is the
//! folder Lyceris looks up; the Java major only picks which Temurin to download.

use anyhow::{anyhow, Result};
use futures::StreamExt;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tauri::Emitter;
use tokio::io::AsyncWriteExt;

/// Written inside `<component>/` once the runtime is extracted and `java -version` works
pub const MARKER_FILE: &str = ".lk-temurin.json";

const API_BASE: &str = "https://api.adoptium.net/v3/assets/latest";

/// Download hosts we follow redirects to (the API answers with GitHub release links)
const ALLOWED_HOSTS: &[&str] = &[
    "api.adoptium.net",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// A JRE is ~45-55 MB; anything far bigger is not what we asked for
const MAX_PACKAGE_BYTES: u64 = 400 * 1024 * 1024;
const DISK_MARGIN_BYTES: u64 = 500 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    Aarch64,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

impl Platform {
    pub fn current() -> Self {
        let os = match std::env::consts::OS {
            "windows" => Os::Windows,
            "macos" => Os::Mac,
            "linux" => Os::Linux,
            _ => Os::Other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => Arch::X64,
            "aarch64" => Arch::Aarch64,
            _ => Arch::Other,
        };
        Self { os, arch }
    }

    fn api_os(self) -> Option<&'static str> {
        match self.os {
            Os::Windows => Some("windows"),
            Os::Mac => Some("mac"),
            Os::Linux => Some("linux"),
            Os::Other => None,
        }
    }

    fn api_arch(self) -> Option<&'static str> {
        match self.arch {
            Arch::X64 => Some("x64"),
            Arch::Aarch64 => Some("aarch64"),
            Arch::Other => None,
        }
    }
}

/// Java distribution for one launch: the instance's choice ("mojang" | "temurin") wins;
/// missing or "global" uses the global setting; anything unknown means Mojang's (today's).
pub fn resolve_distribution(instance: Option<&str>, global: Option<&str>) -> &'static str {
    let pick = |v: Option<&str>| match v {
        Some("temurin") => Some("temurin"),
        Some("mojang") => Some("mojang"),
        _ => None,
    };
    pick(instance).or_else(|| pick(global)).unwrap_or("mojang")
}

/// Values the per-instance setting accepts. None / "global" = follow Settings.
pub fn validate_instance_distribution(value: Option<&str>) -> Result<(), &'static str> {
    match value {
        None | Some("global") | Some("mojang") | Some("temurin") => Ok(()),
        _ => Err("INVALID_JAVA_DISTRIBUTION"),
    }
}

#[cfg(test)]
mod distribution_tests {
    use super::{resolve_distribution, validate_instance_distribution};

    #[test]
    fn instance_choice_wins_over_global() {
        assert_eq!(resolve_distribution(Some("temurin"), Some("mojang")), "temurin");
        assert_eq!(resolve_distribution(Some("mojang"), Some("temurin")), "mojang");
    }

    #[test]
    fn missing_or_global_follows_settings() {
        assert_eq!(resolve_distribution(None, Some("temurin")), "temurin");
        assert_eq!(resolve_distribution(Some("global"), Some("temurin")), "temurin");
        assert_eq!(resolve_distribution(None, None), "mojang");
        assert_eq!(resolve_distribution(Some("global"), Some("graalvm")), "mojang");
    }

    #[test]
    fn only_known_values_are_accepted_per_instance() {
        for ok in [None, Some("global"), Some("mojang"), Some("temurin")] {
            assert!(validate_instance_distribution(ok).is_ok(), "{ok:?}");
        }
        assert!(validate_instance_distribution(Some("graalvm")).is_err());
        assert!(validate_instance_distribution(Some("")).is_err());
    }
}

/// Which Temurin to use for the Java major Minecraft asks for, or `None` = keep Mojang's.
/// Pure (design §3.4 and §3.6).
pub fn temurin_major_for(java_major: u32, loader: &str, platform: Platform) -> Option<u32> {
    platform.api_os()?;
    platform.api_arch()?;
    // Forge processors and LWJGL natives are x64 there: no promise, keep today's behaviour
    if platform.os == Os::Linux && platform.arch == Arch::Aarch64 {
        return None;
    }
    match java_major {
        8 => {
            // Old Forge breaks with the JAR signature checks of modern Java 8 updates
            if loader.eq_ignore_ascii_case("forge") {
                return None;
            }
            // There is no Temurin 8 for Apple Silicon (Mojang's runs through Rosetta)
            if platform.os == Os::Mac && platform.arch == Arch::Aarch64 {
                return None;
            }
            Some(8)
        }
        17 | 21 | 25 => Some(java_major),
        // 16 is not LTS; anything else is unknown
        _ => None,
    }
}

pub fn api_url(major: u32, platform: Platform) -> Option<String> {
    Some(format!(
        "{}/{}/hotspot?os={}&architecture={}&image_type=jre&vendor=eclipse",
        API_BASE,
        major,
        platform.api_os()?,
        platform.api_arch()?
    ))
}

pub fn is_allowed_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https" && url.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ApiRelease {
    binary: ApiBinary,
    release_name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ApiBinary {
    package: ApiPackage,
    image_type: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ApiPackage {
    link: String,
    checksum: String,
    size: u64,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemurinAsset {
    pub link: String,
    pub sha256: String,
    pub size: u64,
    pub name: String,
    pub release: String,
}

/// Picks the JRE package from an API answer. Tolerant parsing; anything odd is an error
/// (and the caller keeps Mojang's Java).
pub fn pick_asset(api_json: &str) -> Result<TemurinAsset> {
    let releases: Vec<ApiRelease> = serde_json::from_str(api_json)?;
    let release = releases
        .into_iter()
        .find(|r| r.binary.image_type.is_empty() || r.binary.image_type == "jre")
        .ok_or_else(|| anyhow!("Adoptium returned no JRE for this platform"))?;
    let package = release.binary.package;

    let url = reqwest::Url::parse(&package.link).map_err(|e| anyhow!("Bad download link: {}", e))?;
    if !is_allowed_url(&url) {
        return Err(anyhow!("Download link host not allowed: {}", package.link));
    }
    let sha256 = package.checksum.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(anyhow!("Missing or invalid SHA-256 checksum"));
    }
    if package.size == 0 || package.size > MAX_PACKAGE_BYTES {
        return Err(anyhow!("Unexpected package size: {}", package.size));
    }
    if !(package.name.ends_with(".zip") || package.name.ends_with(".tar.gz")) {
        return Err(anyhow!("Unexpected package type: {}", package.name));
    }
    Ok(TemurinAsset {
        link: package.link,
        sha256,
        size: package.size,
        name: package.name,
        release: release.release_name,
    })
}

fn http_client() -> Result<reqwest::Client> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            attempt.error("too many redirects")
        } else if is_allowed_url(attempt.url()) {
            attempt.follow()
        } else {
            eprintln!("⚠️ Temurin download: redirect to a host that is not allowed: {}", attempt.url());
            attempt.error("redirect to a host that is not allowed")
        }
    });
    Ok(reqwest::Client::builder()
        .redirect(policy)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .user_agent("LuminaKraftLauncher")
        .build()?)
}

async fn fetch_asset(client: &reqwest::Client, major: u32, platform: Platform) -> Result<TemurinAsset> {
    let url = api_url(major, platform).ok_or_else(|| anyhow!("Unsupported platform"))?;
    let response = client.get(&url).timeout(Duration::from_secs(30)).send().await?.error_for_status()?;
    pick_asset(&response.text().await?)
}

/// Streams the package to `part`, hashing while writing; stops if it grows past `size`.
async fn download_verified(
    client: &reqwest::Client,
    asset: &TemurinAsset,
    part: &Path,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<()> {
    let response = client.get(&asset.link).send().await?.error_for_status()?;
    let mut file = tokio::fs::File::create(part).await?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        downloaded += chunk.len() as u64;
        if downloaded > asset.size {
            return Err(anyhow!("Download is bigger than announced ({} bytes)", asset.size));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        on_progress(downloaded, asset.size);
    }
    file.flush().await?;
    drop(file);
    verify_sha256(&hex::encode(hasher.finalize()), &asset.sha256)
}

pub fn verify_sha256(actual: &str, expected: &str) -> Result<()> {
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(anyhow!("SHA-256 mismatch: expected {}, got {}", expected, actual))
    }
}

/// Resolves a symlink target relative to the link's folder, lexically, and returns the
/// path inside the extraction root, or `None` if it would leave it (or is absolute).
pub fn resolve_link_within(link_path: &Path, target: &Path) -> Option<PathBuf> {
    if target.is_absolute() || target.has_root() {
        return None;
    }
    let mut resolved: Vec<std::ffi::OsString> = link_path
        .parent()
        .map(|p| p.components().filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_os_string()),
            _ => None,
        }).collect())
        .unwrap_or_default();
    for component in target.components() {
        match component {
            Component::Normal(n) => resolved.push(n.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop()?;
            }
            _ => return None,
        }
    }
    Some(resolved.iter().collect())
}

/// An archive entry path must be relative and must not climb out with `..`
fn safe_entry_path(path: &Path) -> Option<PathBuf> {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(n) => clean.push(n),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!clean.as_os_str().is_empty()).then_some(clean)
}

/// `.tar.gz` extraction for macOS/Linux packages: regular files, folders and symlinks only;
/// every path stays inside `dest`; symlinks are created last and only if they point inside;
/// file permissions (the executable bit of `bin/*` and `jspawnhelper`) are kept.
pub fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    use tar::EntryType;
    std::fs::create_dir_all(dest)?;
    let file = std::fs::File::open(archive)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut symlinks: Vec<(PathBuf, PathBuf)> = Vec::new();

    for entry in tar.entries()? {
        let mut entry = entry?;
        let raw_path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        // Metadata records (pax) carry no file
        if matches!(kind, EntryType::XGlobalHeader | EntryType::XHeader) {
            continue;
        }
        let rel = safe_entry_path(&raw_path)
            .ok_or_else(|| anyhow!("Archive entry escapes the folder: {}", raw_path.display()))?;
        let out = dest.join(&rel);
        match kind {
            EntryType::Directory => std::fs::create_dir_all(&out)?,
            EntryType::Regular | EntryType::Continuous => {
                if let Some(parent) = out.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut file = std::fs::File::create(&out)?;
                std::io::copy(&mut entry, &mut file)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = entry.header().mode().unwrap_or(0o644) & 0o777;
                    std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode))?;
                }
            }
            EntryType::Symlink => {
                let target = entry
                    .link_name()?
                    .ok_or_else(|| anyhow!("Symlink without target: {}", rel.display()))?
                    .into_owned();
                if resolve_link_within(&rel, &target).is_none() {
                    return Err(anyhow!("Symlink points outside the folder: {} -> {}", rel.display(), target.display()));
                }
                symlinks.push((out, target));
            }
            other => {
                return Err(anyhow!("Archive entry type not allowed ({:?}): {}", other, rel.display()));
            }
        }
    }

    for (link, target) in symlinks {
        if let Some(parent) = link.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link)?;
        // Tarballs are only used on macOS/Linux; on Windows (tests) links are validated only
        #[cfg(not(unix))]
        let _ = (&link, &target);
    }
    Ok(())
}

fn extract_archive(archive: &Path, name: &str, dest: &Path) -> Result<()> {
    if name.ends_with(".zip") {
        crate::modpack::extraction::extract_zip(&archive.to_path_buf(), &dest.to_path_buf())
    } else {
        extract_tar_gz(archive, dest)
    }
}

/// Temurin packages have exactly one top folder (`jdk-21.0.5+11-jre/`)
pub fn single_root(dir: &Path) -> Result<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    match entries.as_slice() {
        [only] if only.is_dir() => Ok(only.clone()),
        _ => Err(anyhow!("Expected a single top folder in the package, found {}", entries.len())),
    }
}

/// Moves the extracted top folder to `final_dir` with the layout Lyceris looks for:
/// `bin/java(w)` on Windows/Linux, `jre.bundle/Contents/Home/bin/java` on macOS.
pub fn arrange_runtime(extracted_root: &Path, final_dir: &Path, os: Os) -> Result<()> {
    if os == Os::Mac {
        std::fs::create_dir_all(final_dir)?;
        std::fs::rename(extracted_root, final_dir.join("jre.bundle"))?;
    } else {
        std::fs::rename(extracted_root, final_dir)?;
    }
    Ok(())
}

/// Executables that must exist for the runtime to be usable
pub fn runtime_executables(component_dir: &Path, os: Os) -> Vec<PathBuf> {
    match os {
        Os::Windows => vec![
            component_dir.join("bin").join("java.exe"),
            component_dir.join("bin").join("javaw.exe"),
        ],
        Os::Mac => vec![component_dir.join("jre.bundle").join("Contents").join("Home").join("bin").join("java")],
        _ => vec![component_dir.join("bin").join("java")],
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TemurinMarker {
    pub major: u32,
    pub release: String,
    pub sha256: String,
    pub os: String,
    pub arch: String,
    pub installed_at: String,
}

fn read_marker(component_dir: &Path) -> Option<TemurinMarker> {
    let text = std::fs::read_to_string(component_dir.join(MARKER_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn temurin_ready_for(temurin_root: &Path, component: &str, os: Os) -> bool {
    let dir = temurin_root.join(component);
    read_marker(&dir).is_some() && runtime_executables(&dir, os).iter().all(|p| p.is_file())
}

/// Marker present and executables in place (an antivirus may remove java.exe)
pub fn temurin_ready(temurin_root: &Path, component: &str) -> bool {
    temurin_ready_for(temurin_root, component, Platform::current().os)
}

fn is_leftover(name: &str) -> bool {
    name.contains(".tmp-") || name.contains(".del-")
}

fn remove_path(path: &Path) {
    let result = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    if let Err(e) = result {
        eprintln!("⚠️ Could not remove {}: {}", path.display(), e);
    }
}

/// Downloads, verifies and installs Temurin `major` as `<temurin_root>/<component>`.
/// Without Tauri so it can run from tests.
pub async fn install_temurin(
    temurin_root: &Path,
    component: &str,
    major: u32,
    platform: Platform,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<TemurinMarker> {
    tokio::fs::create_dir_all(temurin_root).await?;
    let client = http_client()?;
    let asset = fetch_asset(&client, major, platform).await?;

    if let Some(free) = crate::launcher::free_disk_bytes(temurin_root) {
        let needed = asset.size.saturating_mul(4).saturating_add(DISK_MARGIN_BYTES);
        if free < needed {
            return Err(anyhow!("Not enough disk space for Temurin: {} MB free, {} MB needed", free >> 20, needed >> 20));
        }
    }

    let pid = std::process::id();
    let part = temurin_root.join(format!("{}.tmp-{}.part", component, pid));
    let staging = temurin_root.join(format!("{}.tmp-{}", component, pid));
    let ready = temurin_root.join(format!("{}.tmp-{}-ready", component, pid));
    for leftover in [&part, &staging, &ready] {
        if leftover.exists() {
            remove_path(leftover);
        }
    }

    let result = async {
        download_verified(&client, &asset, &part, on_progress).await?;

        let (part_c, staging_c, ready_c, name) = (part.clone(), staging.clone(), ready.clone(), asset.name.clone());
        tokio::task::spawn_blocking(move || -> Result<()> {
            extract_archive(&part_c, &name, &staging_c)?;
            let root = single_root(&staging_c)?;
            arrange_runtime(&root, &ready_c, platform.os)
        })
        .await??;

        let executables = runtime_executables(&ready, platform.os);
        if let Some(missing) = executables.iter().find(|p| !p.is_file()) {
            return Err(anyhow!("Temurin package has no {}", missing.display()));
        }
        let java = executables.first().cloned().ok_or_else(|| anyhow!("No Java executable"))?;
        match crate::jvm_flags::run_java_probe(&java, &["-version".to_string()]).await {
            crate::jvm_flags::ProbeResult::Ok => {}
            other => return Err(anyhow!("Downloaded Java does not start: {:?}", other)),
        }

        let marker = TemurinMarker {
            major,
            release: asset.release.clone(),
            sha256: asset.sha256.clone(),
            os: platform.api_os().unwrap_or("unknown").to_string(),
            arch: platform.api_arch().unwrap_or("unknown").to_string(),
            installed_at: chrono::Utc::now().to_rfc3339(),
        };
        tokio::fs::write(ready.join(MARKER_FILE), serde_json::to_vec_pretty(&marker)?).await?;

        // Replace a previous (broken or older) copy: rename away first, then delete
        let final_dir = temurin_root.join(component);
        if final_dir.exists() {
            let old = temurin_root.join(format!("{}.del-{}-{}", component, pid, chrono::Utc::now().timestamp_millis()));
            tokio::fs::rename(&final_dir, &old).await?;
            tokio::task::spawn_blocking(move || remove_path(&old));
        }
        tokio::fs::rename(&ready, &final_dir).await?;
        Ok(marker)
    }
    .await;

    for leftover in [&part, &staging, &ready] {
        if leftover.exists() {
            remove_path(leftover);
        }
    }
    result
}

/// Components being downloaded right now (one download per component at a time)
static DOWNLOADS: Lazy<std::sync::Mutex<HashSet<String>>> = Lazy::new(|| std::sync::Mutex::new(HashSet::new()));

pub fn any_download_running() -> bool {
    DOWNLOADS.lock().map(|d| !d.is_empty()).unwrap_or(true)
}

pub fn downloading() -> Vec<String> {
    let mut list: Vec<String> = DOWNLOADS.lock().map(|d| d.iter().cloned().collect()).unwrap_or_default();
    list.sort();
    list
}

struct DownloadGuard(String);

impl DownloadGuard {
    /// `None` if this component is already being downloaded
    fn acquire(component: &str) -> Option<Self> {
        let mut set = DOWNLOADS.lock().ok()?;
        if !set.insert(component.to_string()) {
            return None;
        }
        let guard = Self(component.to_string());
        // Checked after registering: the folder change checks downloads after setting its
        // flag, so one of the two always sees the other
        drop(set);
        (!crate::paths::is_moving()).then_some(guard)
    }
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = DOWNLOADS.lock() {
            set.remove(&self.0);
        }
    }
}

/// Starts the background download (returns at once). Registered before returning, so
/// `any_install_running()` already sees it.
pub fn queue_download(app: tauri::AppHandle, temurin_root: PathBuf, component: String, major: u32) {
    let Some(guard) = DownloadGuard::acquire(&component) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        println!("☕ Downloading Eclipse Temurin {} for {} in the background", major, component);
        let last_percent = std::sync::atomic::AtomicU64::new(u64::MAX);
        let progress_app = app.clone();
        let progress_component = component.clone();
        let on_progress = move |downloaded: u64, total: u64| {
            let percent = (downloaded * 100).checked_div(total).unwrap_or(0);
            if last_percent.swap(percent, std::sync::atomic::Ordering::Relaxed) != percent {
                let _ = progress_app.emit(
                    "java-runtime-progress",
                    serde_json::json!({ "component": progress_component, "major": major, "downloaded": downloaded, "total": total }),
                );
            }
        };
        match install_temurin(&temurin_root, &component, major, Platform::current(), &on_progress).await {
            Ok(marker) => {
                println!("✅ Eclipse Temurin {} ({}) ready for {}", major, marker.release, component);
                let _ = app.emit("java-runtime-ready", serde_json::json!({ "component": component, "major": major }));
            }
            Err(e) => {
                eprintln!("⚠️ Eclipse Temurin {} for {} could not be installed: {}. The standard Java keeps being used.", major, component, e);
                let _ = app.emit("java-runtime-failed", serde_json::json!({ "component": component, "major": major }));
            }
        }
    });
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRuntime {
    pub component: String,
    pub major: u32,
    pub release: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntimeInfo {
    pub installed: Vec<InstalledRuntime>,
    pub downloading: Vec<String>,
}

fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn runtime_dirs(temurin_root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(temurin_root) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(name, _)| !is_leftover(name))
        .collect();
    dirs.sort();
    dirs
}

pub fn installed_runtimes(temurin_root: &Path) -> Vec<InstalledRuntime> {
    runtime_dirs(temurin_root)
        .into_iter()
        .filter_map(|(component, dir)| {
            let marker = read_marker(&dir)?;
            Some(InstalledRuntime { component, major: marker.major, release: marker.release, bytes: dir_size(&dir) })
        })
        .collect()
}

/// Renames every runtime folder to `<component>.del-*` (atomic: from here on
/// `temurin_ready` no longer sees it, so a launch uses Mojang's Java). Returns the bytes
/// they take and the renamed folders, to delete in the background.
pub fn mark_for_removal(temurin_root: &Path) -> Result<(u64, Vec<PathBuf>)> {
    let stamp = format!("{}-{}", std::process::id(), chrono::Utc::now().timestamp_millis());
    let mut bytes = 0;
    let mut renamed = Vec::new();
    for (component, dir) in runtime_dirs(temurin_root) {
        bytes += dir_size(&dir);
        let target = temurin_root.join(format!("{}.del-{}", component, stamp));
        std::fs::rename(&dir, &target)?;
        renamed.push(target);
    }
    Ok((bytes, renamed))
}

pub fn remove_paths(paths: &[PathBuf]) {
    for path in paths {
        remove_path(path);
    }
}

/// Removes half-downloaded (`*.tmp-*`) and pending-delete (`*.del-*`) leftovers.
/// Run at startup, when no download can be in progress.
pub fn cleanup_leftovers(temurin_root: &Path) {
    let Ok(entries) = std::fs::read_dir(temurin_root) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        if is_leftover(&entry.file_name().to_string_lossy()) {
            remove_path(&entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const WIN: Platform = Platform { os: Os::Windows, arch: Arch::X64 };
    const MAC_ARM: Platform = Platform { os: Os::Mac, arch: Arch::Aarch64 };
    const MAC_X64: Platform = Platform { os: Os::Mac, arch: Arch::X64 };
    const LINUX: Platform = Platform { os: Os::Linux, arch: Arch::X64 };
    const LINUX_ARM: Platform = Platform { os: Os::Linux, arch: Arch::Aarch64 };
    const WIN_X86: Platform = Platform { os: Os::Windows, arch: Arch::Other };
    const WIN_ARM: Platform = Platform { os: Os::Windows, arch: Arch::Aarch64 };

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-temurin-test-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn major_table() {
        // java major, loader, platform -> temurin
        let cases = [
            (8, "fabric", WIN, Some(8)),
            (8, "quilt", LINUX, Some(8)),
            (8, "", MAC_X64, Some(8)),
            (8, "forge", WIN, None),   // old Forge + modern Java 8: Mojang
            (8, "Forge", LINUX, None),
            (8, "fabric", MAC_ARM, None), // no Temurin 8 for Apple Silicon
            (16, "fabric", WIN, None),   // not LTS
            (17, "forge", WIN, Some(17)),
            (17, "forge", MAC_ARM, Some(17)),
            (21, "neoforge", LINUX, Some(21)),
            (25, "fabric", WIN, Some(25)),
            (11, "fabric", WIN, None),
            (0, "fabric", WIN, None),
            (21, "fabric", LINUX_ARM, None), // no promise on Linux arm64
            (21, "fabric", WIN_X86, None),
            (21, "fabric", WIN_ARM, Some(21)), // only if the API has a package
        ];
        for (major, loader, platform, expected) in cases {
            assert_eq!(temurin_major_for(major, loader, platform), expected, "{} {} {:?}", major, loader, platform);
        }
    }

    #[test]
    fn api_urls_per_platform() {
        assert_eq!(
            api_url(21, WIN).unwrap(),
            "https://api.adoptium.net/v3/assets/latest/21/hotspot?os=windows&architecture=x64&image_type=jre&vendor=eclipse"
        );
        assert!(api_url(17, MAC_ARM).unwrap().contains("os=mac&architecture=aarch64"));
        assert!(api_url(8, LINUX).unwrap().contains("/8/hotspot?os=linux&architecture=x64"));
        assert_eq!(api_url(21, WIN_X86), None);
    }

    const API_SAMPLE: &str = r#"[{
        "binary": {
            "architecture": "x64", "image_type": "jre", "os": "windows",
            "package": {
                "checksum": "ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789",
                "link": "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5%2B11/OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip",
                "name": "OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip",
                "size": 47185920,
                "unknown_future_field": true
            }
        },
        "release_name": "jdk-21.0.5+11",
        "vendor": "eclipse"
    }]"#;

    #[test]
    fn parses_a_saved_api_answer() {
        let asset = pick_asset(API_SAMPLE).unwrap();
        assert_eq!(asset.release, "jdk-21.0.5+11");
        assert_eq!(asset.size, 47185920);
        assert!(asset.name.ends_with(".zip"));
        assert_eq!(asset.sha256, "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789");
    }

    #[test]
    fn rejects_bad_api_answers() {
        assert!(pick_asset("[]").is_err());
        assert!(pick_asset("{}").is_err());
        assert!(pick_asset("not json").is_err());
        let evil_host = API_SAMPLE.replace("https://github.com", "https://evil.example.com");
        assert!(pick_asset(&evil_host).is_err());
        let http = API_SAMPLE.replace("https://github.com", "http://github.com");
        assert!(pick_asset(&http).is_err());
        let no_checksum = API_SAMPLE.replace("ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789", "");
        assert!(pick_asset(&no_checksum).is_err());
        let huge = API_SAMPLE.replace("47185920", "999999999999");
        assert!(pick_asset(&huge).is_err());
        let exe = API_SAMPLE.replace("_11.zip\"", "_11.msi\"");
        assert!(pick_asset(&exe).is_err());
    }

    #[test]
    fn redirect_policy_hosts() {
        let ok = |s: &str| is_allowed_url(&reqwest::Url::parse(s).unwrap());
        assert!(ok("https://api.adoptium.net/v3/x"));
        assert!(ok("https://github.com/adoptium/x.zip"));
        assert!(ok("https://objects.githubusercontent.com/x"));
        assert!(ok("https://release-assets.githubusercontent.com/x"));
        assert!(!ok("http://github.com/x"));
        assert!(!ok("https://github.com.evil.com/x"));
        assert!(!ok("https://evil.com/github.com"));
    }

    #[test]
    fn sha256_check() {
        let digest = hex::encode(Sha256::digest(b"temurin"));
        assert!(verify_sha256(&digest, &digest.to_uppercase()).is_ok());
        assert!(verify_sha256(&digest, &"0".repeat(64)).is_err());
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn zip_package_is_arranged_like_mojang_runtimes() {
        let dir = temp_dir("zip");
        let archive = dir.join("jre.zip");
        write_zip(&archive, &[
            ("jdk-21.0.5+11-jre/bin/java.exe", b"x"),
            ("jdk-21.0.5+11-jre/bin/javaw.exe", b"x"),
            ("jdk-21.0.5+11-jre/lib/modules", b"x"),
        ]);
        let staging = dir.join("staging");
        extract_archive(&archive, "jre.zip", &staging).unwrap();
        let root = single_root(&staging).unwrap();
        let final_dir = dir.join("java-runtime-delta");
        arrange_runtime(&root, &final_dir, Os::Windows).unwrap();
        for exe in runtime_executables(&final_dir, Os::Windows) {
            assert!(exe.is_file(), "{}", exe.display());
        }
        assert!(final_dir.join("lib").join("modules").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_with_two_top_folders_is_rejected() {
        let dir = temp_dir("two-roots");
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        assert!(single_root(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    enum TarItem<'a> {
        File(&'a str, &'a [u8], u32),
        Dir(&'a str),
        Symlink(&'a str, &'a str),
        HardLink(&'a str, &'a str),
        /// Raw name written without the tar crate's own path checks
        RawFile(&'a str),
    }

    fn write_tar_gz(path: &Path, items: &[TarItem]) {
        let gz = flate2::write::GzEncoder::new(std::fs::File::create(path).unwrap(), flate2::Compression::fast());
        let mut builder = tar::Builder::new(gz);
        for item in items {
            let mut header = tar::Header::new_gnu();
            match item {
                TarItem::File(name, data, mode) => {
                    header.set_entry_type(tar::EntryType::Regular);
                    header.set_size(data.len() as u64);
                    header.set_mode(*mode);
                    builder.append_data(&mut header, name, *data).unwrap();
                }
                TarItem::Dir(name) => {
                    header.set_entry_type(tar::EntryType::Directory);
                    header.set_size(0);
                    header.set_mode(0o755);
                    builder.append_data(&mut header, name, &[][..]).unwrap();
                }
                TarItem::Symlink(name, target) | TarItem::HardLink(name, target) => {
                    let kind = if matches!(item, TarItem::Symlink(..)) { tar::EntryType::Symlink } else { tar::EntryType::Link };
                    header.set_entry_type(kind);
                    header.set_size(0);
                    header.set_mode(0o777);
                    builder.append_link(&mut header, name, target).unwrap();
                }
                TarItem::RawFile(name) => {
                    header.set_entry_type(tar::EntryType::Regular);
                    header.set_size(1);
                    header.set_mode(0o644);
                    let bytes = name.as_bytes();
                    header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
                    header.set_cksum();
                    builder.append(&header, &b"x"[..]).unwrap();
                }
            }
        }
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn tar_package_is_arranged_for_macos() {
        let dir = temp_dir("tar-mac");
        let archive = dir.join("jre.tar.gz");
        write_tar_gz(&archive, &[
            TarItem::Dir("jdk-21.0.5+11-jre/"),
            TarItem::File("jdk-21.0.5+11-jre/Contents/Home/bin/java", b"#!/bin/sh\n", 0o755),
            TarItem::File("jdk-21.0.5+11-jre/Contents/Home/lib/jspawnhelper", b"x", 0o755),
            TarItem::File("jdk-21.0.5+11-jre/Contents/Home/lib/modules", b"x", 0o644),
            // Legitimate relative link, like Temurin's legal/ and libjli.dylib
            TarItem::Symlink("jdk-21.0.5+11-jre/Contents/MacOS/libjli.dylib", "../Home/lib/modules"),
        ]);
        let staging = dir.join("staging");
        extract_tar_gz(&archive, &staging).unwrap();
        let root = single_root(&staging).unwrap();
        let final_dir = dir.join("java-runtime-delta");
        arrange_runtime(&root, &final_dir, Os::Mac).unwrap();
        let java = &runtime_executables(&final_dir, Os::Mac)[0];
        assert!(java.is_file(), "{}", java.display());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(java).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "executable bit kept");
            let helper = final_dir.join("jre.bundle/Contents/Home/lib/jspawnhelper");
            assert_eq!(std::fs::metadata(helper).unwrap().permissions().mode() & 0o111, 0o111);
            let link = final_dir.join("jre.bundle/Contents/MacOS/libjli.dylib");
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tar_on_linux_keeps_bin_layout() {
        let dir = temp_dir("tar-linux");
        let archive = dir.join("jre.tar.gz");
        write_tar_gz(&archive, &[TarItem::File("jdk-17.0.13+11-jre/bin/java", b"x", 0o755)]);
        let staging = dir.join("staging");
        extract_tar_gz(&archive, &staging).unwrap();
        let final_dir = dir.join("java-runtime-gamma");
        arrange_runtime(&single_root(&staging).unwrap(), &final_dir, Os::Linux).unwrap();
        assert!(runtime_executables(&final_dir, Os::Linux)[0].is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tar_rejects_escapes_and_hardlinks() {
        let cases: Vec<(&str, Vec<TarItem>)> = vec![
            ("dotdot", vec![TarItem::RawFile("jre/../../evil")]),
            ("absolute", vec![TarItem::RawFile("/tmp/evil")]),
            ("symlink-out", vec![TarItem::Dir("jre/"), TarItem::Symlink("jre/lib/x", "../../../etc/passwd")]),
            ("symlink-abs", vec![TarItem::Dir("jre/"), TarItem::Symlink("jre/lib/x", "/etc/passwd")]),
            ("hardlink", vec![TarItem::File("jre/a", b"x", 0o644), TarItem::HardLink("jre/b", "jre/a")]),
        ];
        for (name, items) in cases {
            let dir = temp_dir(&format!("tar-bad-{}", name));
            let archive = dir.join("bad.tar.gz");
            write_tar_gz(&archive, &items);
            let dest = dir.join("out");
            assert!(extract_tar_gz(&archive, &dest).is_err(), "{} should be rejected", name);
            assert!(!dir.join("evil").exists() && !dir.parent().unwrap().join("evil").exists());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn link_resolution() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(resolve_link_within(&p("jre/legal/java.base/LICENSE"), &p("../java.base/ASSEMBLY")), Some(p("jre/legal/java.base/ASSEMBLY")));
        assert_eq!(resolve_link_within(&p("jre/Contents/MacOS/libjli.dylib"), &p("../Home/lib/libjli.dylib")), Some(p("jre/Contents/Home/lib/libjli.dylib")));
        assert_eq!(resolve_link_within(&p("jre/x"), &p("../../etc/passwd")), None);
        assert_eq!(resolve_link_within(&p("jre/x"), &p("/etc/passwd")), None);
        assert!(safe_entry_path(&p("jre/../x")).is_none());
        assert!(safe_entry_path(&p("./jre/bin/java")).is_some());
    }

    fn fake_runtime(root: &Path, component: &str, os: Os, with_marker: bool) -> PathBuf {
        let dir = root.join(component);
        for exe in runtime_executables(&dir, os) {
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::write(&exe, b"x").unwrap();
        }
        if with_marker {
            let marker = TemurinMarker {
                major: 21, release: "jdk-21.0.5+11".into(), sha256: "0".repeat(64),
                os: "windows".into(), arch: "x64".into(), installed_at: "2026-11-30T00:00:00Z".into(),
            };
            std::fs::write(dir.join(MARKER_FILE), serde_json::to_vec(&marker).unwrap()).unwrap();
        }
        dir
    }

    #[test]
    fn readiness_checks_marker_and_executables() {
        let root = temp_dir("ready");
        assert!(!temurin_ready_for(&root, "java-runtime-delta", Os::Windows), "missing");

        let dir = fake_runtime(&root, "java-runtime-delta", Os::Windows, false);
        assert!(!temurin_ready_for(&root, "java-runtime-delta", Os::Windows), "no marker");

        fake_runtime(&root, "java-runtime-delta", Os::Windows, true);
        assert!(temurin_ready_for(&root, "java-runtime-delta", Os::Windows), "ready");

        std::fs::remove_file(dir.join("bin").join("javaw.exe")).unwrap();
        assert!(!temurin_ready_for(&root, "java-runtime-delta", Os::Windows), "no javaw.exe");

        fake_runtime(&root, "java-runtime-delta", Os::Windows, true);
        std::fs::remove_file(dir.join("bin").join("java.exe")).unwrap();
        assert!(!temurin_ready_for(&root, "java-runtime-delta", Os::Windows), "no java.exe (antivirus)");

        fake_runtime(&root, "java-runtime-gamma", Os::Mac, true);
        assert!(temurin_ready_for(&root, "java-runtime-gamma", Os::Mac));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removal_renames_first_so_launches_stop_seeing_it() {
        let root = temp_dir("remove");
        fake_runtime(&root, "java-runtime-delta", Os::Windows, true);
        fake_runtime(&root, "jre-legacy", Os::Windows, true);
        std::fs::create_dir_all(root.join("java-runtime-gamma.tmp-1")).unwrap();

        let installed = installed_runtimes(&root);
        assert_eq!(installed.iter().map(|r| r.component.as_str()).collect::<Vec<_>>(), ["java-runtime-delta", "jre-legacy"]);
        assert!(installed.iter().all(|r| r.bytes > 0 && r.major == 21));

        let (bytes, renamed) = mark_for_removal(&root).unwrap();
        assert!(bytes > 0);
        assert_eq!(renamed.len(), 2);
        assert!(!temurin_ready_for(&root, "java-runtime-delta", Os::Windows));
        assert!(installed_runtimes(&root).is_empty());

        remove_paths(&renamed);
        assert!(renamed.iter().all(|p| !p.exists()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn startup_cleanup_removes_only_leftovers() {
        let root = temp_dir("cleanup");
        fake_runtime(&root, "java-runtime-delta", Os::Windows, true);
        std::fs::create_dir_all(root.join("java-runtime-gamma.tmp-42")).unwrap();
        std::fs::write(root.join("java-runtime-gamma.tmp-42.part"), b"x").unwrap();
        std::fs::create_dir_all(root.join("jre-legacy.del-42-1")).unwrap();
        cleanup_leftovers(&root);
        let left: Vec<String> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["java-runtime-delta"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn one_download_per_component() {
        let first = DownloadGuard::acquire("lk-test-component").unwrap();
        assert!(DownloadGuard::acquire("lk-test-component").is_none());
        assert!(any_download_running());
        // Moving the data folder is refused while a Java download writes into it
        assert!(crate::launcher::any_install_running());
        assert!(downloading().contains(&"lk-test-component".to_string()));
        drop(first);
        assert!(DownloadGuard::acquire("lk-test-component").is_some());
    }
}

/// Real downloads of Temurin 8, 17 and 21 for this machine into a fixed cache
/// (`src-tauri/target/temurin-test-cache`, reused between runs), then `java -version`.
/// Needs network: `cargo test -- --ignored temurin_real --nocapture`
#[cfg(test)]
mod real_tests {
    use super::*;

    pub fn cache_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("temurin-test-cache")
    }

    #[tokio::test]
    #[ignore]
    async fn temurin_real() {
        let platform = Platform::current();
        let root = cache_root();
        for (major, component) in [(8, "jre-legacy"), (17, "java-runtime-gamma"), (21, "java-runtime-delta")] {
            if temurin_major_for(major, "fabric", platform).is_none() {
                println!("Temurin {} is not used on this platform; skipped", major);
                continue;
            }
            if !temurin_ready_for(&root, component, platform.os) {
                let progress = |done: u64, total: u64| {
                    if done == total {
                        println!("downloaded {} bytes", total);
                    }
                };
                let marker = install_temurin(&root, component, major, platform, &progress)
                    .await
                    .unwrap_or_else(|e| panic!("Temurin {} install failed: {}", major, e));
                println!("installed {} as {}", marker.release, component);
            }
            assert!(temurin_ready_for(&root, component, platform.os));
            let java = &runtime_executables(&root.join(component), platform.os)[0];
            let result = crate::jvm_flags::run_java_probe(java, &["-version".to_string()]).await;
            println!("Temurin {} ({}) -version -> {:?}", major, java.display(), result);
            assert_eq!(result, crate::jvm_flags::ProbeResult::Ok);
        }
    }
}
