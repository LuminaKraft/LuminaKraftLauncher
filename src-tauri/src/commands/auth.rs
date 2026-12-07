//! Microsoft authentication commands.

use crate::*;

#[tauri::command]
pub(crate) async fn create_microsoft_auth_link() -> Result<String, String> {
    match lyceris::auth::microsoft::create_link() {
        Ok(url) => Ok(url),
        Err(e) => Err(format!("Failed to create Microsoft auth link: {}", e)),
    }
}

/// HTTP client for the Microsoft sign-in calls. `Client::new()` has no timeouts at all, so a
/// network that accepts the connection and then goes silent left the login waiting forever.
/// The read timeout is per read (idle), not a cap on the whole sign-in chain.
pub(crate) fn auth_client() -> reqwest::Client {
    auth_client_with(std::time::Duration::from_secs(10), std::time::Duration::from_secs(30))
}

pub(crate) fn auth_client_with(connect: std::time::Duration, read: std::time::Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(connect)
        .read_timeout(read)
        .build()
        // Only fails when the TLS backend cannot start; fall back to the old behaviour
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[tauri::command]
pub(crate) async fn authenticate_microsoft(code: String) -> Result<MicrosoftAccount, String> {
    let client = auth_client();
    match lyceris::auth::microsoft::authenticate(code, &client).await {
        Ok(account) => Ok(MicrosoftAccount {
            xuid: account.xuid,
            exp: account.exp,
            uuid: account.uuid,
            username: account.username,
            access_token: account.access_token,
            refresh_token: account.refresh_token,
            client_id: account.client_id,
        }),
        Err(e) => Err(format!("Failed to authenticate with Microsoft: {}", crate::auth_refresh::describe(&e))),
    }
}

#[tauri::command]
pub(crate) async fn refresh_microsoft_token(refresh_token: String) -> Result<MicrosoftAccount, String> {
    let account = crate::auth_refresh::refresh_session(&refresh_token).await?;
    Ok(MicrosoftAccount {
        xuid: account.xuid,
        exp: account.exp,
        uuid: account.uuid,
        username: account.username,
        access_token: account.access_token,
        refresh_token: account.refresh_token,
        client_id: account.client_id,
    })
}

#[tauri::command]
pub(crate) async fn validate_microsoft_token(exp: u64) -> Result<bool, String> {
    Ok(lyceris::auth::microsoft::validate(exp))
}

/// The outcome carried by Microsoft's redirect page; None while the player is still signing in
fn read_microsoft_redirect(url: &tauri::Url, expected_state: &str) -> Option<Result<String, String>> {
    let redirect: tauri::Url = lyceris::auth::microsoft::REDIRECT_URI.parse().ok()?;
    if url.scheme() != redirect.scheme() || url.host_str() != redirect.host_str() || url.path() != redirect.path() {
        return None;
    }
    let value = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, v)| v.into_owned());
    if let Some(error) = value("error") {
        return Some(Err(format!("Microsoft authentication error: {error}")));
    }
    let code = value("code")?;
    Some(if value("state").as_deref() == Some(expected_state) {
        Ok(code)
    } else {
        Err("Microsoft authentication error: unexpected state".to_string())
    })
}

#[cfg(test)]
#[test]
fn microsoft_redirect_needs_the_state_of_this_attempt() {
    let read = |url: &str| read_microsoft_redirect(&url.parse().unwrap(), "current");
    let page = "https://login.live.com/oauth20_desktop.srf";
    assert_eq!(read(&format!("{page}?code=c&state=current")), Some(Ok("c".to_string())));
    for bad in ["code=c", "code=c&state=other", "code=c&state=", "error=access_denied"] {
        assert!(matches!(read(&format!("{page}?{bad}")), Some(Err(_))), "{bad}");
    }
    assert_eq!(read(page), None);
    assert_eq!(read("https://evil.example/oauth20_desktop.srf?code=c&state=current"), None);
    assert_eq!(read("https://login.live.com/oauth20_authorize.srf?code=c"), None);
}

#[tauri::command]
pub(crate) async fn open_microsoft_auth_modal(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::{WebviewWindowBuilder, WebviewUrl};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    
    // Create Microsoft auth URL
    let auth_url = match lyceris::auth::microsoft::create_link() {
        Ok(url) => url,
        Err(e) => return Err(format!("Failed to create auth URL: {}", e)),
    };

    // The value this attempt expects back; the redirect of any other attempt is refused
    let expected_state = auth_url
        .parse::<tauri::Url>()
        .ok()
        .and_then(|url| url.query_pairs().find(|(key, _)| key == "state").map(|(_, value)| value.into_owned()))
        .ok_or("Microsoft auth URL has no state")?;

    // Store the result
    let result = Arc::new(Mutex::new(None::<Result<String, String>>));

    // Create a new webview window for authentication
    let auth_window = WebviewWindowBuilder::new(
        &app,
        "microsoft-auth",
        WebviewUrl::External(auth_url.parse().map_err(|e| format!("Invalid URL: {}", e))?),
    )
    .title("Microsoft Authentication")
    .inner_size(600.0, 800.0)
    .center()
    .resizable(true)
    .minimizable(false)
    .maximizable(true)
    .always_on_top(false)
    .build()
    .map_err(|e| format!("Failed to create auth window: {}", e))?;


    
    // Monitor the window URL directly using a polling approach
    let result_check = Arc::clone(&result);
    let window_check = auth_window.clone();
    
    tokio::spawn(async move {
        loop {
            // Get current URL from the window
            if let Ok(current_url) = window_check.url() {
                if let Some(outcome) = read_microsoft_redirect(&current_url, &expected_state) {
                    if let Ok(mut result_guard) = result_check.lock() {
                        *result_guard = Some(outcome);
                    }
                    let _ = window_check.close();
                    break;
                }
            }

            // Check if window is still visible
            if !window_check.is_visible().unwrap_or(false) {
                break;
            }
            
            // Wait 100ms before next check
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });

    // Wait for the result with timeout
    let start_time = std::time::Instant::now();
    let timeout = Duration::from_secs(300); // 5 minutes timeout

    loop {
        // Check if we have a result
        if let Ok(result_guard) = result.lock() {
            if let Some(auth_result) = result_guard.as_ref() {
                return auth_result.clone();
            }
        }

        // Check for timeout
        if start_time.elapsed() > timeout {
            let _ = auth_window.close();
            return Err("Authentication timeout".to_string());
        }

        // Check if window is still open
        if !auth_window.is_visible().unwrap_or(false) {
            return Err("Authentication window was closed".to_string());
        }

        // Wait a bit before checking again
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
