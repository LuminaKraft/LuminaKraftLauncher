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
/// Not covered: lyceris builds its own client for the last profile request
/// (`get_profile`), which keeps having no timeout.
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
        Err(e) => Err(format!("Failed to authenticate with Microsoft: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn refresh_microsoft_token(refresh_token: String) -> Result<MicrosoftAccount, String> {
    let client = auth_client();
    match lyceris::auth::microsoft::refresh(refresh_token, &client).await {
        Ok(account) => Ok(MicrosoftAccount {
            xuid: account.xuid,
            exp: account.exp,
            uuid: account.uuid,
            username: account.username,
            access_token: account.access_token,
            refresh_token: account.refresh_token,
            client_id: account.client_id,
        }),
        Err(e) => Err(format!("Failed to refresh Microsoft token: {}", e)),
    }
}

#[tauri::command]
pub(crate) async fn validate_microsoft_token(exp: u64) -> Result<bool, String> {
    Ok(lyceris::auth::microsoft::validate(exp))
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
                let url_str = current_url.as_str();
                
                // Check if URL is the redirect URL or contains auth parameters
                if url_str.contains("code=") || url_str.contains("error=") || url_str.contains("login.live.com/oauth20_desktop.srf") {
                    let mut found_code = None;
                    let mut found_error = None;
                    
                    for (key, value) in current_url.query_pairs() {
                        if key == "code" {
                            found_code = Some(value.into_owned());
                        } else if key == "error" {
                            found_error = Some(value.into_owned());
                        }
                    }

                    if let Some(code) = found_code {
                        if let Ok(mut result_guard) = result_check.lock() {
                            *result_guard = Some(Ok(code));
                        }
                        let _ = window_check.close();
                        break;
                    } else if let Some(error) = found_error {
                        if let Ok(mut result_guard) = result_check.lock() {
                            *result_guard = Some(Err(format!("Microsoft authentication error: {}", error)));
                        }
                        let _ = window_check.close();
                        break;
                    }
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

#[tauri::command]
pub(crate) async fn update_refreshed_microsoft_token(app: tauri::AppHandle, refreshed_account: MicrosoftAccount) -> Result<(), String> {
    // Emit an event to notify the frontend about the refreshed token
    let _ = app.emit("microsoft-token-refreshed", serde_json::json!({
        "xuid": refreshed_account.xuid,
        "exp": refreshed_account.exp,
        "uuid": refreshed_account.uuid,
        "username": refreshed_account.username,
        "accessToken": refreshed_account.access_token,
        "refreshToken": refreshed_account.refresh_token,
        "clientId": refreshed_account.client_id
    }));

    Ok(())
}
