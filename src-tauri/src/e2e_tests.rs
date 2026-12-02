//! End-to-end install test against a real, public Modrinth modpack.
//!
//! It downloads Minecraft, Java and every mod (hundreds of MB) into the launcher's normal
//! data folder, so it is ignored by default. Run it with:
//!
//!   LK_E2E_MRPACK_URL=<.mrpack url> LK_E2E_LOADER_VERSION=<fabric loader> \
//!     cargo test e2e_ -- --ignored --nocapture
//!
//! Set LK_E2E_KEEP=1 to keep the installed instance afterwards.

use crate::{Modpack, UserSettings};
use serde_json::json;
use std::path::Path;

const TEST_ID: &str = "lk-selftest";

fn test_modpack(url: &str, loader_version: &str) -> Modpack {
    serde_json::from_value(json!({
        "id": TEST_ID,
        "name": "LK Selftest",
        "description": "",
        "version": "e2e",
        "minecraftVersion": std::env::var("LK_E2E_MC_VERSION").unwrap_or_else(|_| "1.20.1".into()),
        "modloader": "fabric",
        "modloaderVersion": loader_version,
        "urlModpackZip": url,
    }))
    .expect("valid modpack json")
}

fn test_settings() -> UserSettings {
    serde_json::from_value(json!({
        "username": "SelfTest",
        "allocatedRam": 4096,
        "authMethod": "offline",
        "microsoftAccount": null,
        "clientToken": null,
        "supabaseAccessToken": null,
        "supabaseAnonKey": null,
        "maxConcurrentDownloads": std::env::var("LK_E2E_CONCURRENCY").ok().and_then(|v| v.parse::<u32>().ok()),
        "maxConcurrentWrites": null,
    }))
    .expect("valid settings json")
}

fn find_leftovers(dir: &Path) -> Vec<String> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            name.ends_with(".part") || name.starts_with("temp_extract")
        })
        .map(|e| e.path().display().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_install_modrinth_pack() {
    let url = std::env::var("LK_E2E_MRPACK_URL").expect("set LK_E2E_MRPACK_URL");
    let loader = std::env::var("LK_E2E_LOADER_VERSION").expect("set LK_E2E_LOADER_VERSION");
    let modpack = test_modpack(&url, &loader);
    let settings = test_settings();
    // The first progress event proves the first install holds its lock
    let first_running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = first_running.clone();
    let progress = move |message: String, pct: f32, _step: String| {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        println!("[{:5.1}%] {}", pct, message);
    };

    // Start an install and, while it runs, try a second one: it must be rejected
    let started = std::time::Instant::now();
    let first = crate::launcher::install_modpack_with_shared_storage(modpack.clone(), settings.clone(), progress, true);
    let second = async {
        while !first_running.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        crate::launcher::install_modpack_with_shared_storage(modpack.clone(), settings.clone(), |_, _, _| {}, true).await
    };
    let (first, second) = tokio::join!(first, second);

    let second_err = second.expect_err("a second concurrent install must be rejected").to_string();
    println!("✔ concurrent install rejected: {}", second_err);
    assert!(second_err.contains("INSTALL_IN_PROGRESS"), "unexpected error: {}", second_err);

    let failed_mods = first.expect("install should succeed");
    println!("✔ install finished in {:.0}s", started.elapsed().as_secs_f32());
    assert!(failed_mods.is_empty(), "mods failed to download: {:?}", failed_mods);

    let instance_dir = crate::filesystem::get_instance_dir(TEST_ID).unwrap();
    assert!(instance_dir.join("instance.json").exists(), "instance.json must be written");

    let leftovers = find_leftovers(&instance_dir);
    assert!(leftovers.is_empty(), "partial/temporary files left behind: {:?}", leftovers);

    let jars: Vec<_> = std::fs::read_dir(instance_dir.join("mods")).unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jar"))
        .collect();
    assert!(!jars.is_empty(), "no mods were installed");
    for jar in &jars {
        let file = std::fs::File::open(jar).unwrap();
        zip::ZipArchive::new(file).unwrap_or_else(|e| panic!("{} is not a valid jar: {}", jar.display(), e));
    }
    println!("✔ {} mods installed, all valid jars, no leftovers", jars.len());

    // A mod the player added by hand must survive an update of the pack
    let player_mod = instance_dir.join("mods").join("player-added-minimap.jar");
    std::fs::copy(&jars[0], &player_mod).unwrap();
    let update = crate::launcher::install_modpack_with_shared_storage(modpack.clone(), settings.clone(), |_, _, _| {}, false).await;
    update.expect("update should succeed");
    assert!(player_mod.exists(), "updating the pack deleted a mod the player added");
    println!("✔ player-added mod kept after update");

    if std::env::var("LK_E2E_KEEP").is_err() {
        let _ = std::fs::remove_dir_all(&instance_dir);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_cancel_install() {
    let url = std::env::var("LK_E2E_MRPACK_URL").expect("set LK_E2E_MRPACK_URL");
    let loader = std::env::var("LK_E2E_LOADER_VERSION").expect("set LK_E2E_LOADER_VERSION");
    let modpack = test_modpack(&url, &loader);
    let settings = test_settings();

    // Cancel as soon as files start downloading
    let downloading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = downloading.clone();
    let progress = move |message: String, _pct: f32, _step: String| {
        if message.contains("downloading") {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    };
    let install = crate::launcher::install_modpack_cancellable(modpack.clone(), settings.clone(), progress, true, std::future::ready(()));
    let cancel = async {
        while !downloading.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(crate::launcher::cancel_install(TEST_ID), "there should be an install to cancel");
    };
    let (result, _) = tokio::join!(install, cancel);
    let err = result.expect_err("cancelled install must return an error").to_string();
    assert_eq!(err, "INSTALL_CANCELLED");
    println!("✔ install cancelled while downloading");

    // The lock must be released: installing again right away works
    let again = crate::launcher::install_modpack_cancellable(modpack, settings, |_, _, _| {}, true, std::future::ready(())).await;
    assert!(again.is_ok(), "install after cancel failed: {:?}", again.err());
    let instance_dir = crate::filesystem::get_instance_dir(TEST_ID).unwrap();
    assert!(!crate::launcher::update_incomplete(&instance_dir), "a finished install must not stay marked");
    assert!(!crate::launcher::cancel_install(TEST_ID), "nothing should be running anymore");
    println!("✔ install works again after cancelling");

    if std::env::var("LK_E2E_KEEP").is_err() {
        let _ = std::fs::remove_dir_all(crate::filesystem::get_instance_dir(TEST_ID).unwrap());
    }
}

/// One install, timed, for measuring downloads on a bad network (see scripts/flaky-proxy.mjs and
/// docs/revision-descargas.md). Prints one `MEASURE` line: ok=1 when every mod arrived with no
/// help, `failed` is the number of mods left for the player to retry. LK_E2E_CONCURRENCY sets
/// the number of parallel downloads. Run it again after a first install so Minecraft is cached.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn e2e_measure_modrinth_install() {
    let url = std::env::var("LK_E2E_MRPACK_URL").expect("set LK_E2E_MRPACK_URL");
    let loader = std::env::var("LK_E2E_LOADER_VERSION").expect("set LK_E2E_LOADER_VERSION");
    // LK_E2E_ID lets several measurements run side by side, each in its own instance folder
    let id = std::env::var("LK_E2E_ID").unwrap_or_else(|_| TEST_ID.to_string());
    let mut modpack = test_modpack(&url, &loader);
    modpack.id = id.clone();
    let settings = test_settings();
    let instance_dir = crate::filesystem::get_instance_dir(&id).unwrap();
    let _ = std::fs::remove_dir_all(&instance_dir);

    let waits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = waits.clone();
    let progress = move |message: String, _pct: f32, _step: String| {
        if message == "progress.waitingForNetwork" {
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    };
    let started = std::time::Instant::now();
    let result = crate::launcher::install_modpack_with_shared_storage(modpack, settings, progress, true).await;
    let secs = started.elapsed().as_secs_f32();
    let (ok, failed, error) = match &result {
        Ok(failed) => (failed.is_empty(), failed.len(), String::new()),
        Err(e) => (false, 0, e.to_string().replace('\n', " ")),
    };
    println!(
        "MEASURE ok={} secs={:.1} failed={} network_waits={} error={:?}",
        ok as u8, secs, failed, waits.load(std::sync::atomic::Ordering::Relaxed), error
    );
    let _ = std::fs::remove_dir_all(&instance_dir);
}
