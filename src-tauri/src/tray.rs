//! "Hide to tray while playing": the launcher window hides when a game starts and comes
//! back when the last hidden-for game exits. The tray icon is only visible meanwhile.

use std::collections::HashSet;
use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

const TRAY_ID: &str = "main-tray";
const MENU_SHOW_ID: &str = "tray-show";

/// Modpacks whose launch hid the window. The window comes back when this empties.
static HIDDEN_FOR: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Builds the (hidden) tray icon once at startup.
pub fn init<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("LuminaKraft Launcher")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == MENU_SHOW_ID {
                show_main_window(app);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app)?;
    tray.set_visible(false)?;
    Ok(())
}

fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Called by the frontend when a game it launched has started and the user wants the
/// launcher out of the way. `show_label` is the translated "Open launcher" menu text.
#[tauri::command]
pub async fn hide_to_tray_for_game(app: AppHandle, modpack_id: String, show_label: String) -> Result<(), String> {
    let tray = app.tray_by_id(TRAY_ID).ok_or("Tray icon not available")?;
    let item = MenuItem::with_id(&app, MENU_SHOW_ID, show_label, true, None::<&str>).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(&app, &[&item]).map_err(|e| e.to_string())?;
    tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
    tray.set_visible(true).map_err(|e| e.to_string())?;

    crate::utils::lock_or_recover(&HIDDEN_FOR).get_or_insert_with(HashSet::new).insert(modpack_id.clone());
    // The game may already have exited (Java rejected its arguments in a fraction of a
    // second) before this command arrived: then on_game_exited has run and nothing would
    // bring the window back. Checked after registering, so an exit from now on is seen.
    if !crate::minecraft::is_game_running(&modpack_id) {
        if let Some(set) = crate::utils::lock_or_recover(&HIDDEN_FOR).as_mut() {
            set.remove(&modpack_id);
        }
        return Ok(());
    }

    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Called from Rust wherever `minecraft-exited-*` is emitted. Brings the window back
/// (so a crash dialog is seen) once no hidden-for game is still running.
pub fn on_game_exited<R: Runtime>(app: &AppHandle<R>, modpack_id: &str) {
    let now_empty = {
        let mut guard = crate::utils::lock_or_recover(&HIDDEN_FOR);
        let Some(set) = guard.as_mut() else { return };
        if !set.remove(modpack_id) {
            return;
        }
        set.is_empty()
    };
    if now_empty {
        show_main_window(app);
        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            let _ = tray.set_visible(false);
        }
    }
}
