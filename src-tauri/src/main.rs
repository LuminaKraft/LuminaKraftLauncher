// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Manager, Emitter};
use serde::{Deserialize, Serialize};
use anyhow::Result;
use std::sync::{Arc, Mutex};

mod launcher;
mod meta;
mod filesystem;
mod image_cache;
mod minecraft;
mod modpack;
mod utils;
#[cfg(test)]
mod test_harness;
#[cfg(all(test, windows))]
mod harness_e2e;
mod oauth;
mod secure_store;
mod virustotal;
mod paths;
mod preflight;
mod parallel_download;
mod tray;
mod discord_presence;
mod share_log;
mod jvm_flags;
mod java_runtime;
mod log_batch;
mod world_backup;
mod auth_refresh;
mod commands;
#[cfg(test)]
mod e2e_tests;
#[cfg_attr(debug_assertions, allow(dead_code))] // init() only runs in release builds
mod log_file;

use crate::launcher::launch_modpack_action;
use commands::*;

/// Validate modpack_id is safe to use in filesystem paths
/// Rejects path traversal attempts and separators
fn validate_modpack_id(modpack_id: &str) -> Result<(), String> {
    if modpack_id.is_empty()
        || modpack_id.contains("..")
        || modpack_id.contains('/')
        || modpack_id.contains('\\')
        // "C:" makes join() replace the whole instances path on Windows
        || modpack_id.contains(':')
        || modpack_id.contains('\0')
        || modpack_id.starts_with('.')
    {
        return Err(format!("Invalid modpack_id: {}", modpack_id));
    }
    Ok(())
}

/// Helper function for serde default values


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Modpack {
    pub id: String,
    #[serde(alias = "nombre")] // Accept both "name" and "nombre" from JSON
    pub name: String,
    #[serde(alias = "descripcion")] // Accept both "description" and "descripcion" from JSON
    pub description: String,
    #[serde(rename = "shortDescription", default)]
    pub short_description: String,
    pub version: String,
    #[serde(rename = "minecraftVersion")]
    pub minecraft_version: String,
    pub modloader: String,
    #[serde(rename = "modloaderVersion")]
    pub modloader_version: String,
    #[serde(rename = "urlModpackZip")]
    pub url_modpack_zip: String,
    #[serde(default)]
    pub gamemode: String,
    #[serde(rename = "isNew", default)]
    pub is_new: bool,
    #[serde(rename = "isActive", default)]
    pub is_active: bool,
    #[serde(rename = "isComingSoon", default)]
    pub is_coming_soon: bool,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub logo: String,
    #[serde(rename = "backgroundImage", alias = "banner_url", alias = "bannerUrl", default)]
    pub banner_url: String,
    #[serde(rename = "featureIcons", default)]
    pub feature_icons: Vec<String>,
    #[serde(default)]
    pub collaborators: Vec<Collaborator>,
    #[serde(rename = "youtubeEmbed", default)]
    pub youtube_embed: Option<String>,
    #[serde(rename = "tiktokEmbed", default)]
    pub tiktok_embed: Option<String>,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(rename = "leaderboardPath", default)]
    pub leaderboard_path: Option<String>,
    /// Modpack category: "official" | "partner" | "community" | None (imported)
    /// Used to determine cleanup behavior and integrity verification
    #[serde(default)]
    pub category: Option<String>,
    /// Expected SHA256 hash of the modpack ZIP file (from server)
    /// Used to verify download integrity
    #[serde(rename = "fileSha256", default)]
    pub file_sha256: Option<String>,
    /// Whether custom mods are allowed for this modpack
    /// If false, aggressive cleanup removes user-added mods
    #[serde(rename = "allowCustomMods")]
    pub allow_custom_mods: Option<bool>,
    /// Whether custom resource packs are allowed for this modpack
    /// If false, aggressive cleanup removes user-added resource packs
    #[serde(rename = "allowCustomResourcepacks")]
    pub allow_custom_resourcepacks: Option<bool>,
    /// Custom relative paths to protect from modification
    #[serde(rename = "customProtectedPaths")]
    pub custom_protected_paths: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Collaborator {
    pub name: String,
    pub logo: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MicrosoftAccount {
    pub xuid: String,
    pub exp: u64,
    pub uuid: String,
    pub username: String,
    #[serde(rename = "accessToken")]
    pub access_token: String,
    #[serde(rename = "refreshToken")]
    pub refresh_token: String,
    #[serde(rename = "clientId")]
    pub client_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UserSettings {
    pub username: String,
    #[serde(rename = "allocatedRam")]
    pub allocated_ram: u32,
    #[serde(default)]
    pub language: String,
    #[serde(rename = "authMethod")]
    pub auth_method: String, // "offline" or "microsoft"
    #[serde(rename = "microsoftAccount")]
    pub microsoft_account: Option<MicrosoftAccount>,
    #[serde(rename = "clientToken")]
    pub client_token: Option<String>,
    #[serde(rename = "supabaseAccessToken")]
    pub supabase_access_token: Option<String>,
    #[serde(rename = "enablePrereleases", default)]
    pub enable_prereleases: bool,
    #[serde(rename = "enableAnimations", default)]
    pub enable_animations: bool,
    #[serde(rename = "supabaseAnonKey")]
    pub supabase_anon_key: Option<String>,
    /// Supabase project URL the CurseForge proxy lives in (local stack in dev); production URL when absent.
    #[serde(rename = "supabaseUrl", default)]
    pub supabase_url: Option<String>,
    #[serde(rename = "maxConcurrentDownloads")]
    pub max_concurrent_downloads: Option<u32>,
    #[serde(rename = "maxConcurrentWrites")]
    pub max_concurrent_writes: Option<u32>,
    /// Java performance profile: "off" | "low" | "balanced" | "high" (missing = off)
    #[serde(rename = "jvmProfile", default, skip_serializing_if = "Option::is_none")]
    pub jvm_profile: Option<String>,
    /// Java distribution: "mojang" (default) or "temurin" (Eclipse Temurin, downloaded on demand)
    #[serde(rename = "javaDistribution", default, skip_serializing_if = "Option::is_none")]
    pub java_distribution: Option<String>,
    /// Zip the worlds (saves/) before an update or reinstall (missing = on)
    #[serde(rename = "backupWorldsBeforeUpdate", default, skip_serializing_if = "Option::is_none")]
    pub backup_worlds_before_update: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstanceMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "installedAt")]
    pub installed_at: String,
    pub modloader: String,
    #[serde(rename = "modloaderVersion")]
    pub modloader_version: String,
    #[serde(rename = "minecraftVersion")]
    pub minecraft_version: String,
    #[serde(rename = "recommendedRam", skip_serializing_if = "Option::is_none")]
    pub recommended_ram: Option<u32>, // Recommended RAM in MB from manifest.json
    #[serde(rename = "ramAllocation", skip_serializing_if = "Option::is_none")]
    pub ram_allocation: Option<String>, // "curseforge" | "recommended" | "custom" | "global"
    #[serde(rename = "customRam", skip_serializing_if = "Option::is_none")]
    pub custom_ram: Option<u32>, // Custom RAM in MB (only used when ramAllocation is "custom")
    /// Integrity data for anti-cheat verification (official/partner modpacks)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity: Option<modpack::integrity::IntegrityData>,
    /// Modpack category for determining verification behavior
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Whether custom mods are allowed (only relevant for official/partner)
    #[serde(rename = "allowCustomMods")]
    pub allow_custom_mods: Option<bool>,
    /// Whether custom resource packs are allowed (only relevant for official/partner)
    #[serde(rename = "allowCustomResourcepacks")]
    pub allow_custom_resourcepacks: Option<bool>,
    /// Custom relative paths to protect from modification
    #[serde(rename = "customProtectedPaths")]
    pub custom_protected_paths: Option<Vec<String>>,
    /// Java performance profile for this instance: "global" or a profile (missing = global)
    #[serde(rename = "jvmProfile", default, skip_serializing_if = "Option::is_none")]
    pub jvm_profile: Option<String>,
    /// Java distribution for this instance: "global", "mojang" or "temurin" (missing = global)
    #[serde(rename = "javaDistribution", default, skip_serializing_if = "Option::is_none")]
    pub java_distribution: Option<String>,
    /// Installed tier ("gama": "low" | "medium" | "high") of a modpack that ships a
    /// `luminakraft-tiers.json`; missing = the modpack has no tiers. Not the JVM profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Mods the launcher itself switched off for the tier, as live paths (`mods/x.jar`; the
    /// parked file is `x.jar.disabled`). Only these `.disabled` files are ever cleaned up or
    /// switched back on. Missing (older instance.json) = nothing is known, nothing is deleted.
    #[serde(rename = "tierParked", default, skip_serializing_if = "Option::is_none")]
    pub tier_parked: Option<Vec<String>>,
    /// Signed original hashes of files parked by the tier for this instance.
    #[serde(
        rename = "tierParkedProof",
        default,
        deserialize_with = "modpack::tiers::deserialize_parked_proof",
        skip_serializing_if = "Option::is_none"
    )]
    pub tier_parked_proof: Option<modpack::tiers::TierParkedProof>,
}

#[allow(unused_must_use)]
fn main() {
    // Release builds have no console: keep stdout/stderr in logs/launcher.log
    #[cfg(not(debug_assertions))]
    log_file::init();
    log_panics_with_time();

    // Linux graphics/display server compatibility setup must run BEFORE Tauri/GTK init
    // Prefer Wayland with automatic fallback to X11, and disable fragile DMABUF path.
    // Also provide a safe software rendering fallback on X11.
    #[cfg(target_os = "linux")]
    {
        use std::env;

        // If the user didn't force a backend, prefer Wayland but allow fallback to X11
        if env::var("GDK_BACKEND").is_err() {
            env::set_var("GDK_BACKEND", "wayland,x11");
        }

        // Force GTK scene renderer to OpenGL for better compatibility on Wayland (avoids Vulkan issues)
        if env::var("GSK_RENDERER").is_err() {
            env::set_var("GSK_RENDERER", "gl");
        }

        // Disable WebKitGTK DMABUF hardware path which can fail with GBM on some drivers
        if env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
            env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }

        // If running under X11 (no Wayland), provide a software rendering fallback to avoid GBM errors
        let is_wayland = env::var("WAYLAND_DISPLAY").is_ok();
        let is_x11 = !is_wayland && env::var("DISPLAY").is_ok();
        if is_x11 && env::var("LIBGL_ALWAYS_SOFTWARE").is_err() {
            env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
        }

        // Log what we decided for easier support/debugging
        eprintln!(
            "[Linux gfx] GDK_BACKEND={:?} GSK_RENDERER={:?} WEBKIT_DISABLE_DMABUF_RENDERER={:?} LIBGL_ALWAYS_SOFTWARE={:?}",
            env::var("GDK_BACKEND").ok(),
            env::var("GSK_RENDERER").ok(),
            env::var("WEBKIT_DISABLE_DMABUF_RENDERER").ok(),
            env::var("LIBGL_ALWAYS_SOFTWARE").ok()
        );

        if !is_wayland && !is_x11 {
            eprintln!("[Linux gfx] Warning: No display server detected (neither WAYLAND_DISPLAY nor DISPLAY set)");
        }
    }

    tauri::Builder::default()
        .manage(oauth::OAuthServerState::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_http::init())
        .invoke_handler(tauri::generate_handler![
            secure_store::secure_store_set,
            get_data_location,
            preflight::preflight_check,
            set_data_location,
            get_launcher_data_dir_path,
            secure_store::secure_store_get,
            secure_store::secure_store_delete,
            virustotal::vt_has_key,
            virustotal::vt_lookup,
            virustotal::vt_upload,
            virustotal::vt_poll,

            get_instance_metadata,
            get_cached_modpack_data,
            update_modpack_cache_json,
            save_modpack_metadata_json,
            get_file_as_data_url,
            image_cache::get_cached_image,
            update_instance_ram_settings,
            update_instance_jvm_settings,
            update_instance_java_settings,
            list_world_backups,
            restore_world_backup,
            get_instance_tiers,
            set_instance_tier,
            get_java_runtime_info,
            remove_java_runtimes,
            get_local_modpacks,
            get_all_instance_metadata,
            install_modpack_with_minecraft,
            install_modpack_with_failed_tracking,
            repair_minecraft,
            launch_modpack_action,
            verify_instance_integrity,
            get_launcher_version,
            get_platform,
            get_system_memory,
            read_modpack_manifest,
            open_url,
            focus_window,
            create_microsoft_auth_link,
            authenticate_microsoft,
            refresh_microsoft_token,
            validate_microsoft_token,
            open_microsoft_auth_modal,
            remove_modpack,
            open_instance_folder,
            get_meta_storage_info,
            list_minecraft_versions,
            stop_instance,
            add_verified_mods_to_instance,
            open_logs_folder,
            cancel_install,
            create_modpack_with_overrides,
            install_modpack_from_local_zip,
            save_modpack_image,
            read_instance_log,
            get_instance_file_paths,
            oauth::start_oauth_server,
            oauth::stop_oauth_server,
            tray::hide_to_tray_for_game,
            discord_presence::discord_presence_set,
            discord_presence::discord_presence_clear,
            share_log::share_instance_log,
            share_log::preview_shared_log,
            share_log::redact_log_text,
            share_log::preview_launcher_log,
            share_log::share_launcher_log,
            share_log::copy_launcher_log,
        ])
        .setup(|app| {
            // Initialize app data directory
            if let Err(e) = std::fs::create_dir_all(
                app.path()
                    .app_data_dir()
                    .expect("Failed to get app data dir")
                    .join("instances")
            ) {
                eprintln!("Failed to create instances directory: {}", e);
            }

            if let Err(error) = utils::install_journal::recover_on_start() {
                eprintln!("Installer startup recovery: {error:#}");
            }

            // Migrate old caches/modpacks to new meta/modpacks location
            if let Err(e) = filesystem::migrate_caches_to_meta() {
                eprintln!("Failed to migrate caches to meta: {}", e);
            }

            if let Err(e) = tray::init(app.handle()) {
                eprintln!("Failed to create tray icon: {}", e);
            }

            // Half-downloaded or pending-delete Temurin folders from a previous session
            if let Ok(root) = temurin_root() {
                if root.exists() {
                    tauri::async_runtime::spawn_blocking(move || java_runtime::cleanup_leftovers(&root));
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_app, event| {
            // Say in launcher.log why the launcher closes, so "it closed by itself" can be explained
            let why = match &event {
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { .. }, .. } => {
                    format!("window '{}' close requested", label)
                }
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => {
                    format!("window '{}' destroyed", label)
                }
                tauri::RunEvent::ExitRequested { code, .. } => exit_requested_reason(*code),
                tauri::RunEvent::Exit => "launcher exiting".to_string(),
                _ => return,
            };
            println!("{}", lifecycle_log_line(&why));
        });
}

/// `code` is None when Tauri closes on its own (no window left) and Some when the
/// app asked to exit (e.g. `exit(0)` from the frontend after installing an update).
fn exit_requested_reason(code: Option<i32>) -> String {
    match code {
        None => "exit requested: no window left open".to_string(),
        Some(code) => format!("exit requested by the app (code {})", code),
    }
}

/// Timestamped line for launcher.log about the app's lifecycle (closing, panics)
fn lifecycle_log_line(what: &str) -> String {
    format!("🚪 [{}] {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), what)
}

/// A panic is printed by Rust without a time; add one so it lines up with the rest of the log
fn log_panics_with_time() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("{}", lifecycle_log_line("panic"));
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn auth_client_gives_up_on_a_server_that_never_answers() {
        use tokio::io::AsyncReadExt;
        use crate::auth_client_with;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Accepts the connection, reads the request and then stays silent
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        });
        let client = auth_client_with(
            std::time::Duration::from_secs(2),
            std::time::Duration::from_millis(300),
        );
        let started = std::time::Instant::now();
        let result = client.get(format!("http://{}/", addr)).send().await;
        let err = result.expect_err("a silent server must end in an error");
        assert!(err.is_timeout(), "expected a timeout, got: {err}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    use super::validate_modpack_id;

    #[test]
    fn modpack_download_progress_shows_megabytes_and_speed_without_translation() {
        use std::sync::{Arc, Mutex};
        let detail = Arc::new(Mutex::new(String::new()));
        let general = Arc::new(Mutex::new("progress.installing".to_string()));
        let mb = 1024 * 1024u64;

        let (general_msg, detail_msg) = super::handle_progress_message(
            &format!("progress.downloadingModpackBytes|{}|{}|{}", 12 * mb, 48 * mb, 2 * mb),
            "downloading_modpack",
            &detail,
            &general,
        );

        assert_eq!(general_msg, "progress.downloadingModpackFiles");
        assert_eq!(detail_msg, "12.0 / 48.0 MB · 2.0 MB/s");
        assert_eq!(*detail.lock().unwrap(), detail_msg, "later steps without a detail keep showing it");

        // A garbled message must not panic or invent numbers
        let (g, _) = super::handle_progress_message("progress.downloadingModpackBytes|abc", "x", &detail, &general);
        assert_ne!(g, "progress.downloadingModpackFiles");
    }

    #[test]
    fn exit_log_tells_a_closed_window_from_an_app_exit() {
        assert_eq!(super::exit_requested_reason(None), "exit requested: no window left open");
        assert_eq!(super::exit_requested_reason(Some(0)), "exit requested by the app (code 0)");
        let line = super::lifecycle_log_line("launcher exiting");
        assert!(line.starts_with("🚪 [") && line.ends_with("] launcher exiting"), "{}", line);
    }

    #[test]
    fn accepts_safe_ids() {
        assert!(validate_modpack_id("luminapack").is_ok());
        assert!(validate_modpack_id("crucismc-2024-spring").is_ok());
        assert!(validate_modpack_id("550e8400-e29b-41d4-a716-446655440000").is_ok());
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(validate_modpack_id("..").is_err());
        assert!(validate_modpack_id("../etc").is_err());
        assert!(validate_modpack_id("foo/../bar").is_err());
    }

    #[test]
    fn rejects_separators() {
        assert!(validate_modpack_id("foo/bar").is_err());
        assert!(validate_modpack_id("foo\\bar").is_err());
    }

    #[test]
    fn rejects_dangerous_prefixes_and_empty() {
        assert!(validate_modpack_id("").is_err());
        assert!(validate_modpack_id(".hidden").is_err());
        assert!(validate_modpack_id("foo\0bar").is_err());
        assert!(validate_modpack_id("C:").is_err());
        assert!(validate_modpack_id("C:evil").is_err());
    }

    #[tokio::test]
    async fn instance_log_and_file_list_reject_unsafe_ids() {
        for id in ["..", "../etc", "foo/bar", "foo\\bar", ""] {
            let err = super::read_instance_log(id.to_string()).await.unwrap_err();
            assert!(err.starts_with("Invalid modpack_id"), "{id:?}: {err}");
            let err = super::get_instance_file_paths(id.to_string()).await.unwrap_err();
            assert!(err.starts_with("Invalid modpack_id"), "{id:?}: {err}");
        }
    }

    #[tokio::test]
    async fn system_memory_matches_full_refresh() {
        // System::new() + refresh_memory() must report the same total as the old new_all()
        let reported = super::get_system_memory().await.unwrap();
        let full = sysinfo::System::new_all().total_memory();
        assert!(reported > 0);
        assert_eq!(reported, full);
    }

    const OLD_INSTANCE_JSON: &str = r#"{
        "id": "pack", "name": "Pack", "version": "1.0.0", "installedAt": "2026-01-01T00:00:00Z",
        "modloader": "forge", "modloaderVersion": "47.2.0", "minecraftVersion": "1.20.1",
        "ramAllocation": "custom", "customRam": 6144,
        "allowCustomMods": true, "allowCustomResourcepacks": true, "customProtectedPaths": null
    }"#;

    #[test]
    fn old_instance_metadata_reads_and_saves_without_new_fields() {
        let metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(metadata.jvm_profile, None);
        let saved = serde_json::to_string(&metadata).unwrap();
        assert!(!saved.contains("jvmProfile"), "{}", saved);
        // A modpack without tiers must keep producing the same instance.json
        assert_eq!(metadata.tier, None);
        assert!(!saved.contains("tier"), "{}", saved);
    }

    #[test]
    fn instance_tier_round_trips() {
        let mut metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        metadata.tier = Some("low".into());
        let saved = serde_json::to_value(&metadata).unwrap();
        assert_eq!(saved["tier"], "low");
        let back: super::InstanceMetadata = serde_json::from_value(saved).unwrap();
        assert_eq!(back.tier.as_deref(), Some("low"));
    }

    #[test]
    fn instance_jvm_profile_round_trips_as_camel_case() {
        let mut metadata: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        metadata.jvm_profile = Some("balanced".into());
        let saved = serde_json::to_value(&metadata).unwrap();
        assert_eq!(saved["jvmProfile"], "balanced");
        let back: super::InstanceMetadata = serde_json::from_value(saved).unwrap();
        assert_eq!(back.jvm_profile.as_deref(), Some("balanced"));
    }

    #[test]
    fn an_old_instance_json_without_tier_parked_round_trips_without_writing_it() {
        let old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(old.tier_parked, None);
        assert!(old.tier_parked_proof.is_none());
        let saved = serde_json::to_string(&old).unwrap();
        assert!(!saved.contains("tierParked"));
        let mut with_marker = old;
        with_marker.tier_parked = Some(vec!["mods/a.jar".into()]);
        let back: super::InstanceMetadata = serde_json::from_str(&serde_json::to_string(&with_marker).unwrap()).unwrap();
        assert_eq!(back.tier_parked, Some(vec!["mods/a.jar".to_string()]));
    }

    #[test]
    fn malformed_tier_parked_proof_does_not_make_legacy_metadata_unreadable() {
        let mut bytes: serde_json::Value = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        bytes["tierParked"] = serde_json::json!(["mods/a.jar"]);
        bytes["tierParkedProof"] = serde_json::json!({"hashes": false, "signature": "bad"});
        let metadata: super::InstanceMetadata = serde_json::from_value(bytes).unwrap();
        assert_eq!(metadata.tier_parked.as_deref(), Some(&["mods/a.jar".to_owned()][..]));
        assert!(metadata.tier_parked_proof.is_none());
        assert!(serde_json::to_value(metadata).unwrap().get("tierParkedProof").is_none());
    }

    #[test]
    fn regenerated_metadata_keeps_the_java_profile() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.jvm_profile = Some("high".into());
        let mut new = crate::filesystem::create_instance_metadata(
            "pack".into(), "Pack".into(), "1.1.0".into(), "forge".into(), "47.3.0".into(), "1.20.1".into(),
        );
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.jvm_profile.as_deref(), Some("high"));
        // The old instance had "custom" 6144 MB: kept after update/repair
        assert_eq!(new.ram_allocation.as_deref(), Some("custom"));
        assert_eq!(new.custom_ram, Some(6144));
    }

    fn regenerated(recommended: Option<u32>) -> super::InstanceMetadata {
        let mut new = crate::filesystem::create_instance_metadata(
            "pack".into(), "Pack".into(), "1.1.0".into(), "forge".into(), "47.3.0".into(), "1.20.1".into(),
        );
        // Same default the installer writes (launcher.rs)
        new.recommended_ram = recommended;
        new.ram_allocation = Some(if recommended.is_some() { "recommended" } else { "global" }.to_string());
        new
    }

    #[test]
    fn regenerated_metadata_keeps_global_ram() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.ram_allocation = Some("global".into());
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("global"));
        // The custom value is remembered for the slider even when not in use
        assert_eq!(new.custom_ram, Some(6144));
    }

    #[test]
    fn regenerated_metadata_takes_the_new_recommended_ram() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.ram_allocation = Some("recommended".into());
        old.custom_ram = None;
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("recommended"));
        assert_eq!(new.recommended_ram, Some(8192));

        // Recommended RAM gone from the new version: the installer default (global) stays
        let mut new = regenerated(None);
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("global"));
        assert_eq!(new.custom_ram, None);
    }

    #[test]
    fn custom_ram_without_a_value_is_not_carried_over() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.custom_ram = None; // "custom" but no value: would silently mean global
        let mut new = regenerated(Some(8192));
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.ram_allocation.as_deref(), Some("recommended"));
    }

    #[test]
    fn user_settings_without_jvm_profile_still_parse() {
        let settings: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "P", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        })).unwrap();
        assert_eq!(settings.jvm_profile, None);
        let with: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "P", "allocatedRam": 4096, "authMethod": "offline", "jvmProfile": "low",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        })).unwrap();
        assert_eq!(with.jvm_profile.as_deref(), Some("low"));
    }

    #[tokio::test]
    async fn update_instance_jvm_settings_validates_before_touching_disk() {
        let bad_id = super::update_instance_jvm_settings("../etc".into(), Some("low".into())).await;
        assert!(bad_id.is_err());
        let bad_profile = super::update_instance_jvm_settings("lk-test-no-such-pack".into(), Some("turbo".into())).await;
        assert_eq!(bad_profile, Err("INVALID_PROFILE".to_string()));
    }

    #[tokio::test]
    async fn update_instance_java_settings_validates_before_touching_disk() {
        let bad_id = super::update_instance_java_settings("../etc".into(), Some("temurin".into())).await;
        assert!(bad_id.is_err());
        let bad_value = super::update_instance_java_settings("lk-test-no-such-pack".into(), Some("graalvm".into())).await;
        assert_eq!(bad_value, Err("INVALID_JAVA_DISTRIBUTION".to_string()));
    }

    #[test]
    fn the_server_category_wins_over_instance_json() {
        use super::effective_category;
        assert_eq!(effective_category(Some("official"), Some("community")).as_deref(), Some("official"));
        assert_eq!(effective_category(None, Some("partner")).as_deref(), Some("partner"));
        // Unknown server values are ignored
        assert_eq!(effective_category(Some("weird"), Some("official")).as_deref(), Some("official"));
        assert_eq!(effective_category(None, None), None);
    }

    #[tokio::test]
    async fn world_backup_commands_validate_before_touching_disk() {
        assert!(super::list_world_backups("../etc".into()).await.is_err());
        assert!(super::restore_world_backup("../etc".into(), "2026-01-01_00-00-00.zip".into()).await.is_err());
        let bad_name = super::restore_world_backup("lk-test-no-such-pack".into(), "../../x.zip".into()).await;
        assert_eq!(bad_name, Err("WORLD_BACKUP_INVALID_NAME".to_string()));
    }

    #[test]
    fn world_backup_setting_is_optional_and_on_by_default() {
        let settings: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "Steve", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null
        }))
        .unwrap();
        assert_eq!(settings.backup_worlds_before_update, None);
        assert_ne!(settings.backup_worlds_before_update, Some(false), "missing must mean on");
        let off: super::UserSettings = serde_json::from_value(serde_json::json!({
            "username": "Steve", "allocatedRam": 4096, "authMethod": "offline",
            "microsoftAccount": null, "clientToken": null, "supabaseAccessToken": null,
            "supabaseAnonKey": null, "maxConcurrentDownloads": null, "maxConcurrentWrites": null,
            "backupWorldsBeforeUpdate": false
        }))
        .unwrap();
        assert_eq!(off.backup_worlds_before_update, Some(false));
    }

    #[test]
    fn instance_java_distribution_round_trips_and_is_optional() {
        let old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        assert_eq!(old.java_distribution, None);
        // Not written when unset, so older launchers read the same file
        assert!(serde_json::to_value(&old).unwrap().get("javaDistribution").is_none());

        let mut with = old.clone();
        with.java_distribution = Some("temurin".into());
        let json = serde_json::to_value(&with).unwrap();
        assert_eq!(json["javaDistribution"], "temurin");
        let back: super::InstanceMetadata = serde_json::from_value(json).unwrap();
        assert_eq!(back.java_distribution.as_deref(), Some("temurin"));
    }

    #[test]
    fn regenerated_metadata_keeps_the_java_distribution() {
        let mut old: super::InstanceMetadata = serde_json::from_str(OLD_INSTANCE_JSON).unwrap();
        old.java_distribution = Some("temurin".into());
        let mut new = regenerated(None);
        crate::filesystem::carry_over_user_fields(&old, &mut new);
        assert_eq!(new.java_distribution.as_deref(), Some("temurin"));
    }
}
