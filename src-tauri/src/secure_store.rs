//! Secrets (Microsoft tokens) in the OS credential store instead of the webview's
//! localStorage, which any process running as the user can read in plain text.
//!
//! Windows Credential Manager limits each entry to 2560 bytes and the Microsoft
//! account JSON can be larger, so values are split into chunks:
//! `<key>#count` holds the number of chunks and `<key>#0..n` the data.
//!
//! Windows, macOS and Linux (Secret Service: GNOME Keyring, KWallet...) are supported.
//! If the store is missing or locked (a Linux desktop without a secret service, other
//! systems) the commands return an error and the frontend keeps using localStorage.

const SERVICE: &str = "LuminaKraftLauncher";

/// One operation at a time: a `set` deletes the old chunks and then writes the new ones,
/// so two saves running together (or a read in between) could mix chunks of both values
/// and leave the tokens unreadable.
static STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn locked<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // A panic inside an earlier operation poisons the lock; the store itself is still usable
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f()
}
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
const CHUNK_SIZE: usize = 2000;

/// Only simple names: the key ends up in the credential's name
fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 64 || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err("Invalid secure store key".to_string());
    }
    Ok(())
}

/// The only secret the webview needs back. The rest are used from Rust, so a script
/// running in the page must not be able to ask for them.
fn check_readable_by_webview(key: &str) -> Result<(), String> {
    if key != "microsoft_account" {
        return Err("KEY_NOT_READABLE".to_string());
    }
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod imp {
    use super::{CHUNK_SIZE, SERVICE};

    fn entry(name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())
    }

    fn read_count(key: &str) -> Result<Option<usize>, String> {
        match entry(&format!("{}#count", key))?.get_password() {
            Ok(count) => count.parse().map(Some).map_err(|e| format!("Corrupt secure store entry: {}", e)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn delete(key: &str) -> Result<(), String> {
        if let Some(count) = read_count(key)? {
            for i in 0..count {
                match entry(&format!("{}#{}", key, i))?.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        match entry(&format!("{}#count", key))?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn set(key: &str, value: &str) -> Result<(), String> {
        delete(key)?;
        let chunks: Vec<&[u8]> = value.as_bytes().chunks(CHUNK_SIZE).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            entry(&format!("{}#{}", key, i))?.set_secret(chunk).map_err(|e| e.to_string())?;
        }
        // Written last: a half-written value is never read back as complete
        entry(&format!("{}#count", key))?.set_password(&chunks.len().to_string()).map_err(|e| e.to_string())
    }

    pub fn get(key: &str) -> Result<Option<String>, String> {
        let Some(count) = read_count(key)? else { return Ok(None) };
        let mut bytes = Vec::new();
        for i in 0..count {
            match entry(&format!("{}#{}", key, i))?.get_secret() {
                Ok(chunk) => bytes.extend_from_slice(&chunk),
                Err(keyring::Error::NoEntry) => return Ok(None),
                Err(e) => return Err(e.to_string()),
            }
        }
        String::from_utf8(bytes).map(Some).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
mod imp {
    const UNSUPPORTED: &str = "SECURE_STORE_UNSUPPORTED";
    pub fn delete(_key: &str) -> Result<(), String> { Err(UNSUPPORTED.to_string()) }
    pub fn set(_key: &str, _value: &str) -> Result<(), String> { Err(UNSUPPORTED.to_string()) }
    pub fn get(_key: &str) -> Result<Option<String>, String> { Err(UNSUPPORTED.to_string()) }
}

/// Read a secret from Rust code (the VirusTotal key never has to travel back to the webview)
pub fn read_secret(key: &str) -> Result<Option<String>, String> {
    validate_key(key)?;
    locked(|| imp::get(key))
}

#[tauri::command]
pub async fn secure_store_set(key: String, value: String) -> Result<(), String> {
    validate_key(&key)?;
    tokio::task::spawn_blocking(move || locked(|| imp::set(&key, &value))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn secure_store_get(key: String) -> Result<Option<String>, String> {
    check_readable_by_webview(&key)?;
    tokio::task::spawn_blocking(move || locked(|| imp::get(&key))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn secure_store_delete(key: String) -> Result<(), String> {
    validate_key(&key)?;
    tokio::task::spawn_blocking(move || locked(|| imp::delete(&key))).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{check_readable_by_webview, validate_key};

    #[test]
    fn the_webview_can_only_read_the_microsoft_account() {
        assert!(check_readable_by_webview("microsoft_account").is_ok());
        assert_eq!(check_readable_by_webview("virustotal_api_key").unwrap_err(), "KEY_NOT_READABLE");
        assert!(check_readable_by_webview("microsoft_account#0").is_err());
        assert!(check_readable_by_webview("").is_err());
    }

    #[test]
    fn keys_are_simple_names() {
        assert!(validate_key("microsoft_account").is_ok());
        assert!(validate_key("").is_err());
        assert!(validate_key("a#0").is_err());
        assert!(validate_key("../x").is_err());
    }

    /// Writes to the real credential store, so it's opt-in:
    /// cargo test secure_store_roundtrip -- --ignored
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    #[test]
    #[ignore]
    fn secure_store_roundtrip() {
        let key = "lk_selftest_secret";
        let big = "x".repeat(5000) + "ñ€"; // several chunks + multi-byte characters
        super::imp::set(key, &big).unwrap();
        assert_eq!(super::imp::get(key).unwrap().as_deref(), Some(big.as_str()));
        super::imp::set(key, "short").unwrap();
        assert_eq!(super::imp::get(key).unwrap().as_deref(), Some("short"));
        super::imp::delete(key).unwrap();
        assert_eq!(super::imp::get(key).unwrap(), None);
    }
}
