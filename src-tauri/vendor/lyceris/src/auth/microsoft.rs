use oauth2::{AuthUrl, ClientId, CsrfToken, RedirectUrl, Scope, TokenUrl};
use reqwest::{Client, RequestBuilder};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{error::Error, util::base64::decode_base64};

// LuminaKraft changes to this file are listed in vendor/lyceris/VENDORED.md

#[cfg(test)]
thread_local! {
    static TEST_BASE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The provider URL; tests point it at a local fake server instead.
fn endpoint(url: &str) -> String {
    #[cfg(test)]
    if let Some(base) = TEST_BASE.with(|base| base.borrow().clone()) {
        let path = url.splitn(4, '/').nth(3).unwrap_or_default();
        return format!("{base}/{path}");
    }
    url.to_string()
}

/// Sends one step of the sign-in chain. A reply that is not a success is never read as data,
/// and error messages never carry the response body.
async fn send_step<T: DeserializeOwned>(request: RequestBuilder, step: &str) -> crate::Result<T> {
    let response = request.send().await?;
    let status = response.status();
    let body = response.bytes().await?;
    if status.is_success() {
        return serde_json::from_slice(&body)
            .map_err(|_| Error::AuthUnavailable(format!("unreadable {step} response")));
    }
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let code = json.get("error").and_then(|v| v.as_str()).unwrap_or_default();
    if matches!(code, "invalid_grant" | "interaction_required" | "consent_required") {
        return Err(Error::AuthRevoked(code.to_string()));
    }
    if status.as_u16() == 408 || status.as_u16() == 429 || status.is_server_error() {
        return Err(Error::AuthUnavailable(format!("{step} returned HTTP {}", status.as_u16())));
    }
    // Xbox explains why an account cannot be used with a numeric XErr code
    let xerr = json.get("XErr").and_then(|v| v.as_u64()).map(|x| format!(" (XErr {x})")).unwrap_or_default();
    let missing = if status.as_u16() == 404 { " (profile not found)" } else { "" };
    Err(Error::Authentication(format!("{step} rejected with HTTP {}{xerr}{missing}", status.as_u16())))
}

fn require(value: &str, field: &str) -> crate::Result<()> {
    if value.trim().is_empty() {
        return Err(Error::AuthUnavailable(format!("response without {field}")));
    }
    Ok(())
}

/// The client ID for Microsoft authentication.
pub static CLIENT_ID: &str = "00000000402b5328";
/// The redirect URI for Microsoft authentication.
pub static REDIRECT_URI: &str = "https://login.live.com/oauth20_desktop.srf";
/// The authorization URL for Microsoft authentication.
pub static AUTH_URL: &str = "https://login.live.com/oauth20_authorize.srf";
/// The token URL for Microsoft authentication.
pub static TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";

/// Represents the token received from Microsoft after authentication.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct MSToken {
    access_token: String,
    refresh_token: String,
}

/// Represents the token received from Xbox Live after authentication.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
struct XboxToken {
    issue_instant: String,
    not_after: String,
    token: String,
}

/// Represents the response from the Minecraft API after successful authentication.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MinecraftResponse {
    pub username: String,
    pub access_token: String,
    pub expires_in: u32,
}

/// Represents the token received from Xbox Live's XSTS service.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
struct XstsToken {
    token: String,
    display_claims: DisplayClaims,
}

/// Represents the display claims returned by the XSTS token.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct DisplayClaims {
    xui: Vec<Xui>,
}

/// Represents a user's Xbox Live identity.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Xui {
    uhs: String,
}

/// Represents a user's skin in Minecraft.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Skin {
    id: String,
    state: String,
    url: String,
    variant: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
}

/// Represents a user's cape in Minecraft.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Cape {
    id: String,
    state: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
}

/// Represents a user's profile in Minecraft, including skins and capes.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct UserProfile {
    pub id: Option<String>,
    pub name: Option<String>,
    skins: Option<Vec<Skin>>,
    capes: Option<Vec<Cape>>,
    path: Option<String>,
    error: Option<String>,
    #[serde(rename = "errorMessage")]
    error_message: Option<String>,
}

/// Represents the decoded JWT from Minecraft authentication.
#[derive(Debug, Deserialize, Clone)]
pub struct MCJWTDecoded {
    xuid: String,
    exp: u64,
}

/// Represents a Minecraft account with authentication details.
#[derive(Deserialize, Serialize, Default, Debug, Clone)]
pub struct MinecraftAccount {
    pub xuid: String,
    pub exp: u64,
    pub uuid: String,
    pub username: String,
    pub access_token: String,
    pub refresh_token: String,
    pub client_id: String,
}

/// Creates the authorization link for Microsoft authentication.
///
/// # Returns
/// A result containing the authorization URL as a string.
pub fn create_link() -> crate::Result<String> {
    let auth_url = AuthUrl::new(AUTH_URL.to_string())?;
    let token_url = TokenUrl::new(TOKEN_URL.to_string())?;

    let client = oauth2::basic::BasicClient::new(
        ClientId::new(CLIENT_ID.to_string()),
        None,
        auth_url,
        Some(token_url),
    )
    .set_redirect_uri(RedirectUrl::new(REDIRECT_URI.to_string())?);

    let (authorize_url, _) = client
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new(
            "service::user.auth.xboxlive.com::MBI_SSL".to_string(),
        ))
        .add_extra_param("prompt", "select_account")
        .url();

    Ok(authorize_url.to_string())
}

#[cfg(test)]
#[test]
fn oauth_url_keeps_microsoft_contract_without_the_oauth_transport() {
    let url = reqwest::Url::parse(&create_link().unwrap()).unwrap();
    assert_eq!(url.origin().ascii_serialization(), "https://login.live.com");
    assert_eq!(url.path(), "/oauth20_authorize.srf");
    let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(query.get("response_type").unwrap(), "code");
    assert_eq!(query.get("redirect_uri").unwrap(), REDIRECT_URI);
    assert_eq!(query.get("client_id").unwrap(), CLIENT_ID);
    assert!(!query.get("state").unwrap().is_empty());
}

/// Authenticates the user using the provided authorization code.
///
/// # Parameters
/// - `code`: The authorization code received from the Microsoft authentication process.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the authenticated `MinecraftAccount`.
pub async fn authenticate(
    code: String,
    client: &Client,
) -> crate::Result<MinecraftAccount> {
    let ms_token = get_ms_token(&code, client).await?;
    let xbox_token = get_xbox_token(&ms_token.access_token, client).await?;
    let xsts_token = get_xsts_token(&xbox_token.token, client).await?;
    let userhash = xsts_token
        .display_claims
        .xui
        .first()
        .ok_or(Error::Authentication("No XUI claims found.".to_string()))?
        .uhs
        .clone();

    obtain_minecraft_account(&xsts_token.token, &userhash, ms_token.refresh_token, client).await
}

/// Refreshes the access token using the provided refresh token.
///
/// # Parameters
/// - `refresh_token`: The refresh token used to obtain a new access token.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the refreshed `MinecraftAccount`.
pub async fn refresh(
    refresh_token: String,
    client: &Client,
) -> crate::Result<MinecraftAccount> {
    require(&refresh_token, "refresh token")?;
    let ms_token = request_ms_token(
        client,
        &[
            ("client_id", CLIENT_ID),
            ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
            ("grant_type", "refresh_token"),
            ("redirect_uri", REDIRECT_URI),
            ("refresh_token", &refresh_token),
        ],
    )
    .await?;
    let xbox_token = get_xbox_token(&ms_token.access_token, client).await?;
    let xsts_token = get_xsts_token(&xbox_token.token, client).await?;
    let userhash = xsts_token
        .display_claims
        .xui
        .first()
        .ok_or(Error::Authentication("No XUI claims found.".to_string()))?
        .uhs
        .clone();

    obtain_minecraft_account(&xsts_token.token, &userhash, ms_token.refresh_token, client).await
}

/// Obtains the Minecraft account details using the provided tokens.
///
/// # Parameters
/// - `xsts_token`: The XSTS token for authentication.
/// - `userhash`: The user hash obtained from the XSTS token.
/// - `refresh_token`: The refresh token for obtaining new access tokens.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the authenticated `MinecraftAccount`.
async fn obtain_minecraft_account(
    xsts_token: &str,
    userhash: &str,
    refresh_token: String,
    client: &Client,
) -> crate::Result<MinecraftAccount> {
    let token = get_minecraft_token(xsts_token, userhash, client).await?;
    require(&token.access_token, "Minecraft token")?;
    let profile = get_profile(&token.access_token, client).await?;
    let jwt = parse_login_token(&token.access_token)?;
    require(profile.id.as_deref().unwrap_or_default(), "profile id")?;
    require(profile.name.as_deref().unwrap_or_default(), "profile name")?;

    Ok(MinecraftAccount {
        xuid: jwt.xuid,
        exp: jwt.exp,
        uuid: profile.id.unwrap_or_default(),
        username: profile.name.unwrap_or_default(),
        access_token: token.access_token,
        refresh_token,
        client_id: CLIENT_ID.to_string(),
    })
}

/// Retrieves the Microsoft token using the provided authorization code.
///
/// # Parameters
/// - `code`: The authorization code received from the Microsoft authentication process.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the `MSToken`.
async fn get_ms_token(code: &str, client: &Client) -> crate::Result<MSToken> {
    request_ms_token(
        client,
        &[
            ("client_id", CLIENT_ID),
            ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", REDIRECT_URI),
        ],
    )
    .await
}

async fn request_ms_token(client: &Client, form: &[(&str, &str)]) -> crate::Result<MSToken> {
    let token: MSToken = send_step(client.post(endpoint(TOKEN_URL)).form(form), "Microsoft token").await?;
    require(&token.access_token, "access token")?;
    require(&token.refresh_token, "refresh token")?;
    Ok(token)
}

/// Retrieves the Xbox token using the provided Microsoft token.
///
/// # Parameters
/// - `ms_token`: The Microsoft access token.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the `XboxToken`.
async fn get_xbox_token(ms_token: &str, client: &Client) -> crate::Result<XboxToken> {
    let body = serde_json::json!( {
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": ms_token
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    });

    fetch_token(
        "https://user.auth.xboxlive.com/user/authenticate",
        body,
        client,
    )
    .await
}

/// Retrieves the XSTS token using the provided Xbox token.
///
/// # Parameters
/// - `xbox_token`: The Xbox token for authentication.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the `XstsToken`.
async fn get_xsts_token(xbox_token: &str, client: &Client) -> crate::Result<XstsToken> {
    let body = serde_json::json!( {
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbox_token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    });

    fetch_token(
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        body,
        client,
    )
    .await
}

/// Fetches a token from the specified URL using the provided body.
///
/// # Parameters
/// - `url`: The URL to fetch the token from.
/// - `body`: The body of the request containing necessary parameters.
/// - `client`: The HTTP client used for making requests.
///
/// # Returns
/// A result containing the deserialized response of type `T`.
async fn fetch_token<T: for<'de> Deserialize<'de>>(
    url: &str,
    body: serde_json::Value,
    client: &Client,
) -> crate::Result<T> {
    send_step(client.post(endpoint(url)).json(&body), "Xbox").await
}

/// Returns player's Minecraft data.
///
/// # Parameters
/// - `xsts_token`: Xbox token.
/// - `userhash`: Hash value.
/// - `client`: Reqwest client.
/// 
/// # Returns
/// A result containing the `MinecraftResponse`.
async fn get_minecraft_token(
    xsts_token: &str,
    userhash: &str,
    client: &Client,
) -> crate::Result<MinecraftResponse> {
    let body = serde_json::json!({
        "identityToken": format!("XBL3.0 x={};{}", userhash, xsts_token)
    });

    let url = endpoint("https://api.minecraftservices.com/authentication/login_with_xbox");
    send_step(client.post(url).json(&body), "Minecraft login").await
}

/// Parses login token.
///
/// # Parameters
/// - `mc_token`: Token to be parsed.
///
/// # Returns
/// A result containing the `MCJWTDecoded`.
fn parse_login_token(mc_token: &str) -> crate::Result<MCJWTDecoded> {
    let base64_url = mc_token
        .split('.')
        .nth(1)
        .ok_or(Error::MalformedToken("not a JWT".to_string()))?;

    let decoded_bytes = decode_base64(base64_url)?;
    let json_payload = String::from_utf8(decoded_bytes)?;

    let decoded: MCJWTDecoded = serde_json::from_str(&json_payload)?;

    Ok(decoded)
}

/// Retrieves the Minecraft profile using the provided access token.
///
/// # Parameters
/// - `access_token`: The access token for authentication.
///
/// # Returns
/// A result containing the `UserProfile`.
async fn get_profile(access_token: &str, client: &Client) -> crate::Result<UserProfile> {
    let url = endpoint("https://api.minecraftservices.com/minecraft/profile");
    let profile: UserProfile =
        send_step(client.get(url).bearer_auth(access_token), "Minecraft profile").await?;
    if profile.error.is_some() {
        return Err(Error::Authentication("Minecraft profile not found".to_string()));
    }
    Ok(profile)
}

/// Validates the expiration time of the token.
///
/// # Parameters
/// - `exp`: The expiration time of the token.
///
/// # Returns
/// A boolean indicating whether the token is still valid.
pub fn validate(exp: u64) -> bool {
    exp > SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "System time error")
        .unwrap()
        .as_secs()
}

#[cfg(test)]
mod provider_responses {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    // (status, body) per step: Microsoft token, Xbox, XSTS, Minecraft login, profile
    type Routes = Arc<Mutex<Vec<(u16, String)>>>;
    // payload: {"xuid":"1","exp":4102444800}
    const JWT: &str = "x.eyJ4dWlkIjoiMSIsImV4cCI6NDEwMjQ0NDgwMH0.y";

    fn healthy() -> Vec<(u16, String)> {
        [
            r#"{"access_token":"FAKE-MS","refresh_token":"FAKE-REFRESH"}"#.to_string(),
            r#"{"IssueInstant":"a","NotAfter":"b","Token":"t"}"#.to_string(),
            r#"{"Token":"t","DisplayClaims":{"xui":[{"uhs":"h"}]}}"#.to_string(),
            format!(r#"{{"username":"u","access_token":"{JWT}","expires_in":1}}"#),
            r#"{"id":"uuid","name":"Fake"}"#.to_string(),
        ]
        .into_iter()
        .map(|body| (200, body))
        .collect()
    }

    fn serve() -> Routes {
        let routes: Routes = Arc::new(Mutex::new(healthy()));
        let shared = routes.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        TEST_BASE.with(|cell| *cell.borrow_mut() = Some(base));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    data.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&data).to_lowercase();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len: usize = text
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .map_or(0, |v| v.trim().parse().unwrap());
                        if data.len() >= end + 4 + len {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&data).to_string();
                let step = match head.split_whitespace().nth(1).unwrap_or("") {
                    "/oauth20_token.srf" => 0,
                    "/user/authenticate" => 1,
                    "/xsts/authorize" => 2,
                    "/authentication/login_with_xbox" => 3,
                    _ => 4,
                };
                let (status, body) = shared.lock().unwrap()[step].clone();
                let _ = write!(stream, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        routes
    }

    async fn run(routes: &Routes, step: usize, status: u16, body: &str) -> crate::Result<MinecraftAccount> {
        let mut set = healthy();
        set[step] = (status, body.to_string());
        *routes.lock().unwrap() = set;
        refresh("FAKE-OLD".into(), &Client::new()).await
    }

    #[tokio::test]
    async fn only_a_complete_successful_chain_gives_an_account() {
        let routes = serve();
        *routes.lock().unwrap() = healthy();
        let account = refresh("FAKE-OLD".into(), &Client::new()).await.unwrap();
        assert_eq!((account.uuid.as_str(), account.username.as_str()), ("uuid", "Fake"));

        for step in 0..5 {
            for status in [408, 429, 500, 502, 503] {
                let result = run(&routes, step, status, r#"{"message":"later"}"#).await;
                assert!(matches!(result, Err(Error::AuthUnavailable(_))), "step {step} {status}: {result:?}");
            }
            for status in [400, 401, 403] {
                let result = run(&routes, step, status, "{}").await;
                assert!(matches!(result, Err(Error::Authentication(_))), "step {step} {status}: {result:?}");
            }
        }

        let revoked = run(&routes, 0, 400, r#"{"error":"invalid_grant"}"#).await;
        assert!(matches!(revoked, Err(Error::AuthRevoked(_))), "{revoked:?}");
        let xbox = run(&routes, 2, 401, r#"{"XErr":2148916233}"#).await.unwrap_err().to_string();
        assert!(xbox.contains("2148916233"), "{xbox}");

        for (step, body) in [
            (0, r#"{"access_token":"","refresh_token":"r"}"#),
            (0, r#"{"access_token":"a","refresh_token":""}"#),
            (3, r#"{"username":"u","access_token":"","expires_in":1}"#),
            (4, "{}"),
            (4, r#"{"id":"","name":"Fake"}"#),
            (4, r#"{"id":"uuid","name":""}"#),
            (4, "<html>captive portal</html>"),
        ] {
            let result = run(&routes, step, 200, body).await;
            assert!(matches!(result, Err(Error::AuthUnavailable(_))), "{body}: {result:?}");
        }

        // The token must not end up in the message
        let odd = run(&routes, 3, 200, r#"{"username":"u","access_token":"SECRET-NOT-JWT","expires_in":1}"#).await;
        assert!(!odd.unwrap_err().to_string().contains("SECRET"));
        assert!(refresh(String::new(), &Client::new()).await.is_err());
    }

    #[tokio::test]
    async fn a_lost_connection_is_not_a_revoked_session() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        TEST_BASE.with(|cell| *cell.borrow_mut() = Some(base));
        let result = refresh("FAKE-OLD".into(), &Client::new()).await;
        assert!(matches!(result, Err(Error::Reqwest(_))), "{result:?}");
    }
}
