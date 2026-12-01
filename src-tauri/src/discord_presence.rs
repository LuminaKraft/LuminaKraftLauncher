//! Discord Rich Presence: "Playing LuminaKraft · <modpack>" on the player's Discord profile.
//!
//! All IPC runs on one background thread fed by a channel, so a missing or slow Discord
//! never blocks a Tauri command. Every failure is silent: no Discord, no presence.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use discord_rich_presence::activity::{Activity, Assets, Button, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// Application ID from the Discord Developer Portal (the app's name is what Discord shows,
/// e.g. "Playing LuminaKraft"). Empty = Rich Presence is off.
const DISCORD_APP_ID: &str = "1577344454811975841";
const WEBSITE_URL: &str = "https://luminakraft.com";

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub details: String,
    pub state: Option<String>,
    /// Unix time in milliseconds; shows an elapsed timer
    pub started_at: Option<i64>,
    pub image_url: Option<String>,
    pub image_text: Option<String>,
    pub button_label: Option<String>,
}

enum Msg {
    Set(Presence),
    Clear,
}

static SENDER: OnceLock<Mutex<Sender<Msg>>> = OnceLock::new();

fn sender() -> Option<&'static Mutex<Sender<Msg>>> {
    if DISCORD_APP_ID.is_empty() {
        return None;
    }
    Some(SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || worker(rx));
        Mutex::new(tx)
    }))
}

fn worker(rx: Receiver<Msg>) {
    let mut client = DiscordIpcClient::new(DISCORD_APP_ID);
    let mut connected = false;

    for msg in rx {
        // Discord may have been opened (or restarted) since the last message: retry lazily
        if !connected {
            connected = client.connect().is_ok();
            if !connected {
                continue;
            }
        }
        let result = match &msg {
            Msg::Set(p) => client.set_activity(build_activity(p)),
            Msg::Clear => client.clear_activity(),
        };
        if result.is_err() {
            // Connection dropped (Discord closed): reconnect once and resend
            connected = client.reconnect().is_ok();
            if connected {
                let _ = match &msg {
                    Msg::Set(p) => client.set_activity(build_activity(p)),
                    Msg::Clear => client.clear_activity(),
                };
            }
        }
    }
}

fn build_activity(p: &Presence) -> Activity<'_> {
    let mut activity = Activity::new().details(p.details.as_str());
    if let Some(state) = &p.state {
        activity = activity.state(state.as_str());
    }
    if let Some(start) = p.started_at {
        activity = activity.timestamps(Timestamps::new().start(start));
    }
    if let Some(url) = p.image_url.as_deref().filter(|u| u.starts_with("https://")) {
        let mut assets = Assets::new().large_image(url);
        if let Some(text) = &p.image_text {
            assets = assets.large_text(text.as_str());
        }
        activity = activity.assets(assets);
    }
    if let Some(label) = &p.button_label {
        activity = activity.buttons(vec![Button::new(label.as_str(), WEBSITE_URL)]);
    }
    activity
}

fn send(msg: Msg) {
    if let Some(tx) = sender() {
        let _ = tx.lock().unwrap().send(msg);
    }
}

/// Shows (or replaces) the player's Discord activity. No-op when Discord isn't running.
#[tauri::command]
pub fn discord_presence_set(presence: Presence) {
    send(Msg::Set(presence));
}

/// Removes the player's Discord activity (setting turned off).
#[tauri::command]
pub fn discord_presence_clear() {
    send(Msg::Clear);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_non_https_images() {
        let p = Presence {
            details: "Playing".into(),
            state: None,
            started_at: Some(1),
            image_url: Some("http://example.com/a.png".into()),
            image_text: None,
            button_label: None,
        };
        let json = serde_json::to_value(build_activity(&p)).unwrap();
        assert!(json.get("assets").is_none());
        assert_eq!(json["details"], "Playing");
    }
}
