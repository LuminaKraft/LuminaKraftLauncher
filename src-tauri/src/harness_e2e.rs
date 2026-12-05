//! Native Windows window for the libtest-only harness.
use crate::test_harness::{self, MARKER};
use std::path::PathBuf;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "local-e2e-fixture";

#[tauri::command]
fn harness_identity(window: tauri::WebviewWindow) -> Result<String, String> {
    if window.label() != LABEL {
        return Err("Not the local harness window".into());
    }
    let fixture = test_harness::active()
        .map_err(|error| error.to_string())?
        .ok_or("Harness fixture is disabled")?;
    let identity = fixture.root.join(".lk-test-owner");
    std::fs::read_to_string(identity).map_err(|error| error.to_string())
}

#[test]
#[ignore = "isolated native E2E entry, requires the Windows harness driver"]
fn harness_native_window() {
    let fixture =
        test_harness::initialize(None, None).expect("Run through the isolated Tauri harness");
    let port: u16 = std::env::var("LK_HARNESS_UI_PORT")
        .unwrap()
        .parse()
        .unwrap();
    assert!(port > 0);
    let profile = fixture.root.join("webview");
    assert!(!profile.exists());
    let mut context = tauri::generate_context!(test = true);
    let config = context.config_mut();
    config.identifier = "dev.luminakraft.testharness".into();
    config.app.windows.clear();
    config.app.security.capabilities.clear();
    config.app.security.csp = Some(tauri::utils::config::Csp::Policy(
        "default-src 'self'; connect-src 'self' http://ipc.localhost; img-src 'self' data:; style-src 'self' 'unsafe-inline'".into()
    ));
    config.bundle.active = false;
    config.bundle.create_updater_artifacts = Default::default();
    config.build.dev_url = Some(format!("http://127.0.0.1:{port}").parse().unwrap());
    let url = format!("http://127.0.0.1:{port}/tests/harness/fixture.html")
        .parse()
        .unwrap();
    println!("{MARKER}: native fixture");
    tauri::Builder::default()
        .any_thread()
        .invoke_handler(tauri::generate_handler![
            harness_identity,
            super::commands::instance::get_instance_metadata
        ])
        .setup(move |app| {
            app.add_capability(
                tauri::ipc::CapabilityBuilder::new("local-harness")
                    .window(LABEL)
                    .permission("core:event:allow-listen")
                    .permission("core:event:allow-unlisten"),
            )?;
            let profile: PathBuf = profile;
            let window =
                WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External("about:blank".parse()?))
                    .title("LuminaKraft Launcher · E2E")
                    .data_directory(profile)
                    .on_navigation(move |target| target.as_str() == "about:blank" || *target == url)
                    .build()?;
            if let Some(window) = app.get_webview_window(window.label()) {
                window.show()?;
            }
            Ok(())
        })
        .run(context)
        .expect("Native fixture window");
}
