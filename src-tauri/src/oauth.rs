use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use tauri::{AppHandle, Emitter, Manager, Wry};

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct CallbackPayload {
    access_token: String,
    refresh_token: String,
    provider_token: Option<String>,
    provider_refresh_token: Option<String>,
}

/// A login the player abandons must not leave its server running
const OAUTH_SERVER_LIFETIME: std::time::Duration = std::time::Duration::from_secs(10 * 60);

// Stop flag of the most recent OAuth server. Each server has its own flag: with a single
// shared flag, starting a new login reset it and every abandoned server kept running.
pub struct OAuthServerState {
    pub current: Mutex<Arc<AtomicBool>>,
}

impl Default for OAuthServerState {
    fn default() -> Self {
        Self {
            current: Mutex::new(Arc::new(AtomicBool::new(false))),
        }
    }
}

/// Pages allowed to deliver OAuth tokens (the auth-callback page on the website)
fn is_allowed_origin(origin: &str) -> bool {
    matches!(origin, "https://luminakraft.com" | "https://www.luminakraft.com")
}

/// The `Access-Control-Allow-Origin` to answer with. It must name the exact page that
/// asked: always sending `https://luminakraft.com` made the browser block the login when
/// the site was opened as `www.luminakraft.com`. Unknown origins get the main site, which
/// the browser then rejects.
fn cors_origin(origin: Option<&str>) -> &str {
    match origin {
        Some(o) if is_allowed_origin(o) => o,
        _ => "https://luminakraft.com",
    }
}

fn allow_origin_header(origin: Option<&str>) -> tiny_http::Header {
    tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], cors_origin(origin).as_bytes())
        .expect("static header name and an allowed origin are valid")
}

/// Two tokens and their provider counterparts take a few KB
const MAX_CALLBACK_BODY: u64 = 64 * 1024;

#[derive(Debug)]
enum BodyError {
    TooLarge,
    Unreadable(String),
}

/// Reads a callback body without letting the sender decide how much memory it takes
fn read_limited_body(reader: impl std::io::Read) -> Result<String, BodyError> {
    use std::io::Read;
    let mut content = Vec::new();
    reader
        .take(MAX_CALLBACK_BODY + 1)
        .read_to_end(&mut content)
        .map_err(|e| BodyError::Unreadable(e.to_string()))?;
    if content.len() as u64 > MAX_CALLBACK_BODY {
        return Err(BodyError::TooLarge);
    }
    String::from_utf8(content).map_err(|e| BodyError::Unreadable(e.to_string()))
}

fn handle_request(
    mut request: tiny_http::Request,
    app_handle: &AppHandle<Wry>,
) -> Result<bool, String> {
    let origin = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Origin"))
        .map(|h| h.value.as_str().to_string());

    // --- CORS Preflight ---
    if request.method().as_str() == "OPTIONS" {
        let response = tiny_http::Response::empty(200)
            .with_header(allow_origin_header(origin.as_deref()))
            .with_header("Access-Control-Allow-Methods: POST, OPTIONS".parse::<tiny_http::Header>().unwrap())
            .with_header("Access-Control-Allow-Headers: Content-Type".parse::<tiny_http::Header>().unwrap());
        request.respond(response).map_err(|e| e.to_string())?;
        return Ok(false); // Continue to next request
    }

    // --- Method Validation ---
    if request.method().as_str() != "POST" {
        let response = tiny_http::Response::from_string("Method Not Allowed")
            .with_status_code(405);
        request.respond(response).map_err(|e| e.to_string())?;
        return Ok(false);
    }

    // --- Origin Validation ---
    // Only the official callback page may hand us tokens. Browsers set Origin themselves,
    // so any other website POSTing here (login-CSRF: logging the player into the
    // attacker's account) is rejected.
    if !origin.as_deref().is_some_and(is_allowed_origin) {
        eprintln!("⚠️ OAuth callback rejected from origin {:?}", origin);
        let response = tiny_http::Response::from_string("Forbidden").with_status_code(403);
        request.respond(response).map_err(|e| e.to_string())?;
        return Ok(false);
    }

    // --- Body Parsing ---
    // A malformed request is answered with 400 and ignored; it must not shut the server
    // down, or a single bad request would break the player's login.
    let content = match read_limited_body(request.as_reader()) {
        Ok(content) => content,
        Err(e) => {
            let (status, reason) = match e {
                BodyError::TooLarge => (413, "too large".to_string()),
                BodyError::Unreadable(reason) => (400, reason),
            };
            eprintln!("⚠️ OAuth callback body rejected: {}", reason);
            let response = tiny_http::Response::from_string("Bad Request").with_status_code(status);
            request.respond(response).map_err(|e| e.to_string())?;
            return Ok(false);
        }
    };

    // Parse JSON body expecting {"access_token": "...", "refresh_token": "..."}
    let payload: CallbackPayload = match serde_json::from_str(&content) {
        Ok(payload) => payload,
        Err(e) => {
            eprintln!("⚠️ OAuth callback JSON invalid: {}", e);
            let response = tiny_http::Response::from_string("Bad Request").with_status_code(400);
            request.respond(response).map_err(|e| e.to_string())?;
            return Ok(false);
        }
    };

    if payload.access_token.is_empty() || payload.refresh_token.is_empty() {
        let response = tiny_http::Response::from_string("Bad Request: Missing tokens")
            .with_status_code(400);
        request.respond(response).map_err(|e| e.to_string())?;
        return Ok(false);
    }

    // --- Emit Event to Frontend ---
    app_handle
        .emit("oauth-callback", payload)
        .map_err(|e| format!("Failed to emit event: {}", e))?;

    // --- Respond to the OAuth Provider ---
    let response = tiny_http::Response::from_string("Authentication successful! You can close this window.")
        .with_header(allow_origin_header(origin.as_deref()));
    request.respond(response).map_err(|e| e.to_string())?;

    // Signal successful handling and server shutdown
    Ok(true)
}

#[tauri::command]
pub fn start_oauth_server(app_handle: AppHandle<Wry>) -> Result<u16, String> {
    let port = portpicker::pick_unused_port().ok_or("No free ports available")?;
    let server_addr = format!("127.0.0.1:{}", port);

    let server = tiny_http::Server::http(&server_addr)
        .map_err(|e| format!("Failed to start server: {}", e))?;

    // Stop the previous login's server (if any) and give this one its own flag
    let state = app_handle.state::<OAuthServerState>();
    let shutdown_flag = Arc::new(AtomicBool::new(false));
    {
        let mut current = state.current.lock().map_err(|e| e.to_string())?;
        current.store(true, Ordering::SeqCst);
        *current = shutdown_flag.clone();
    }
    let started = std::time::Instant::now();

    std::thread::spawn(move || {
        println!("OAuth server listening on {}", server_addr);

        // Use a timeout-based approach to check for shutdown
        loop {
            // Check if shutdown was requested
            if shutdown_flag.load(Ordering::SeqCst) {
                println!("OAuth server shutdown requested.");
                break;
            }
            if started.elapsed() > OAUTH_SERVER_LIFETIME {
                println!("OAuth server timed out waiting for the login.");
                break;
            }

            // Try to receive a request with a short timeout
            match server.recv_timeout(std::time::Duration::from_millis(500)) {
                Ok(Some(request)) => {
                    match handle_request(request, &app_handle) {
                        Ok(true) => {
                            println!("OAuth callback received. Shutting down server.");
                            break; // Exit loop and shut down
                        }
                        Ok(false) => {
                            // Request handled, continue to next
                        }
                        Err(e) => {
                            eprintln!("Error handling request: {}", e);
                            break;
                        }
                    }
                }
                Ok(None) => {
                    // Timeout, continue loop to check shutdown flag
                }
                Err(e) => {
                    eprintln!("Server error: {}", e);
                    break;
                }
            }
        }
    });

    Ok(port)
}

#[tauri::command]
pub fn stop_oauth_server(app_handle: AppHandle<Wry>) -> Result<(), String> {
    let state = app_handle.state::<OAuthServerState>();
    state.current.lock().map_err(|e| e.to_string())?.store(true, Ordering::SeqCst);
    println!("OAuth server stop requested.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{cors_origin, is_allowed_origin, read_limited_body, BodyError, MAX_CALLBACK_BODY};

    #[test]
    fn callback_bodies_have_a_size_limit() {
        assert_eq!(read_limited_body(&b"{}"[..]).unwrap(), "{}");
        let at_limit = vec![b'a'; MAX_CALLBACK_BODY as usize];
        assert_eq!(read_limited_body(&at_limit[..]).unwrap().len(), at_limit.len());
        let over = vec![b'a'; MAX_CALLBACK_BODY as usize + 1];
        assert!(matches!(read_limited_body(&over[..]), Err(BodyError::TooLarge)));
        assert!(matches!(read_limited_body(std::io::repeat(b'a')), Err(BodyError::TooLarge)));
        assert!(matches!(read_limited_body(&[0xff_u8][..]), Err(BodyError::Unreadable(_))));
    }

    #[test]
    fn cors_answers_with_the_page_that_asked() {
        assert_eq!(cors_origin(Some("https://www.luminakraft.com")), "https://www.luminakraft.com");
        assert_eq!(cors_origin(Some("https://luminakraft.com")), "https://luminakraft.com");
        assert_eq!(cors_origin(Some("https://evil.example")), "https://luminakraft.com");
        assert_eq!(cors_origin(None), "https://luminakraft.com");
        // Builds without panicking for every case
        let _ = super::allow_origin_header(Some("https://www.luminakraft.com"));
    }

    #[test]
    fn only_the_official_site_can_deliver_tokens() {
        assert!(is_allowed_origin("https://luminakraft.com"));
        assert!(is_allowed_origin("https://www.luminakraft.com"));
        assert!(!is_allowed_origin("https://luminakraft.com.evil.example"));
        assert!(!is_allowed_origin("http://luminakraft.com"));
        assert!(!is_allowed_origin("null"));
        assert!(!is_allowed_origin("https://evil.example"));
    }
}
