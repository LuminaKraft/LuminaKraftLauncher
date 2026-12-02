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
/// Key of the LuminaKraft logo in the portal's Rich Presence → Art Assets
const DEFAULT_IMAGE_KEY: &str = "luminakraft";
const DEFAULT_IMAGE_TEXT: &str = "LuminaKraft";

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

/// How often to look for Discord again while it is closed, so a presence set before
/// Discord opened (e.g. "Playing" when Discord starts mid-game) still shows up
const RECONNECT_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

fn worker(rx: Receiver<Msg>) {
    let mut client = DiscordIpcClient::new(DISCORD_APP_ID);
    let mut connected = false;
    // Last message, resent when Discord is found again
    let mut last: Option<Msg> = None;

    loop {
        match rx.recv_timeout(RECONNECT_EVERY) {
            Ok(msg) => last = Some(msg),
            Err(mpsc::RecvTimeoutError::Timeout) if connected || last.is_none() => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {} // retry the pending message
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let Some(msg) = &last else { continue };
        if !connected {
            connected = client.connect().is_ok();
            if !connected {
                continue;
            }
        }
        if send_to(&mut client, msg).is_err() {
            // Connection dropped (Discord closed): reconnect once and resend
            connected = client.reconnect().is_ok() && send_to(&mut client, msg).is_ok();
        }
    }
}

fn send_to(client: &mut DiscordIpcClient, msg: &Msg) -> Result<(), discord_rich_presence::error::Error> {
    match msg {
        Msg::Set(p) => client.set_activity(build_activity(p)),
        Msg::Clear => client.clear_activity(),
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
    // The modpack's logo when it has one; otherwise the LuminaKraft logo uploaded to the
    // portal (without an image Discord shows a "?", it never falls back to the app icon)
    let assets = match p.image_url.as_deref().filter(|u| u.starts_with("https://")) {
        Some(url) => {
            let assets = Assets::new().large_image(url);
            match &p.image_text {
                Some(text) => assets.large_text(text.as_str()),
                None => assets,
            }
        }
        None => Assets::new()
            .large_image(DEFAULT_IMAGE_KEY)
            .large_text(DEFAULT_IMAGE_TEXT),
    };
    activity = activity.assets(assets);
    if let Some(label) = &p.button_label {
        activity = activity.buttons(vec![Button::new(label.as_str(), WEBSITE_URL)]);
    }
    activity
}

fn send(msg: Msg) {
    if let Some(tx) = sender() {
        let _ = crate::utils::lock_or_recover(tx).send(msg);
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

    fn presence(image_url: Option<&str>) -> Presence {
        Presence {
            details: "Playing".into(),
            state: None,
            started_at: Some(1),
            image_url: image_url.map(Into::into),
            image_text: Some("My Pack".into()),
            button_label: None,
        }
    }

    #[test]
    fn non_https_image_falls_back_to_the_luminakraft_logo() {
        let json =
            serde_json::to_value(build_activity(&presence(Some("http://example.com/a.png"))))
                .unwrap();
        assert_eq!(json["assets"]["large_image"], DEFAULT_IMAGE_KEY);
        assert_eq!(json["assets"]["large_text"], DEFAULT_IMAGE_TEXT);
        assert_eq!(json["details"], "Playing");
    }

    #[test]
    fn no_image_shows_the_luminakraft_logo() {
        let json = serde_json::to_value(build_activity(&presence(None))).unwrap();
        assert_eq!(json["assets"]["large_image"], DEFAULT_IMAGE_KEY);
    }

    #[test]
    fn modpack_logo_is_used_when_present() {
        let json = serde_json::to_value(build_activity(&presence(Some(
            "https://cdn.example.com/logo.png",
        ))))
        .unwrap();
        assert_eq!(
            json["assets"]["large_image"],
            "https://cdn.example.com/logo.png"
        );
        assert_eq!(json["assets"]["large_text"], "My Pack");
    }
}
