use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex,
};
use url::Url;

pub const CLIENT_ID: &str = env!("SPOTIFY_CLIENT_ID");
pub const REDIRECT: &str = env!("SPOTIFY_REDIRECT_URI");
const SCOPES: &str = "streaming user-read-email user-read-private user-read-playback-state user-modify-playback-state user-library-read user-library-modify playlist-read-private playlist-read-collaborative";

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}
struct Token {
    value: String,
    expires: Instant,
}
pub struct Auth {
    http: reqwest::Client,
    token: Mutex<Option<Token>>,
    flow: Mutex<()>,
    cancel: tokio::sync::Notify,
}

fn credential() -> Result<keyring::Entry, String> {
    keyring::Entry::new("spotifolder", "refresh_token")
        .map_err(|_| "Windows Credential Manager unavailable".into())
}
fn random() -> String {
    let mut bytes = [0u8; 64];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}
pub fn callback_code(target: &str, expected_state: &str) -> Result<String, String> {
    let url = Url::parse(&format!("http://127.0.0.1{target}")).map_err(|_| "Invalid callback")?;
    if url.path() != "/callback" {
        return Err("Unexpected callback path".into());
    }
    let pairs: Vec<_> = url.query_pairs().collect();
    let states: Vec<_> = pairs.iter().filter(|(k, _)| k == "state").collect();
    if states.len() != 1 || states[0].1 != expected_state {
        return Err("Callback state did not match".into());
    }
    if pairs.iter().any(|(k, _)| k == "error") {
        return Err("Spotify login was declined".into());
    }
    let codes: Vec<_> = pairs.iter().filter(|(k, _)| k == "code").collect();
    if codes.len() != 1 || codes[0].1.is_empty() {
        return Err("No authorization code".into());
    }
    Ok(codes[0].1.to_string())
}

impl Auth {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .expect("HTTP client"),
            token: Mutex::new(None),
            flow: Mutex::new(()),
            cancel: tokio::sync::Notify::new(),
        })
    }
    pub fn has_login(&self) -> bool {
        credential()
            .and_then(|e| e.get_password().map_err(|_| "No saved login".into()))
            .is_ok()
    }
    async fn exchange(&self, fields: &[(&str, &str)]) -> Result<TokenReply, String> {
        let response = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(fields)
            .send()
            .await
            .map_err(|_| "Cannot reach Spotify login service")?;
        if !response.status().is_success() {
            return Err(if response.status().as_u16() == 400 {
                "Spotify login expired or was rejected; sign in again".into()
            } else {
                format!(
                    "Spotify token endpoint returned {}",
                    response.status().as_u16()
                )
            });
        }
        response
            .json()
            .await
            .map_err(|_| "Invalid Spotify token response".into())
    }
    async fn save(&self, reply: TokenReply) -> Result<String, String> {
        if let Some(refresh) = reply.refresh_token {
            credential()?
                .set_password(&refresh)
                .map_err(|_| "Could not save refresh token in Credential Manager")?;
        }
        let value = reply.access_token.clone();
        *self.token.lock().await = Some(Token {
            value: reply.access_token,
            expires: Instant::now() + Duration::from_secs(reply.expires_in),
        });
        Ok(value)
    }
    pub async fn access_token(&self) -> Result<String, String> {
        if let Some(token) = self.token.lock().await.as_ref() {
            if token.expires > Instant::now() + Duration::from_secs(300) {
                return Ok(token.value.clone());
            }
        }
        let _flow = self.flow.lock().await;
        if let Some(token) = self.token.lock().await.as_ref() {
            if token.expires > Instant::now() + Duration::from_secs(300) {
                return Ok(token.value.clone());
            }
        }
        let refresh = credential()?
            .get_password()
            .map_err(|_| "Sign in to Spotify first")?;
        let reply = self
            .exchange(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", CLIENT_ID),
            ])
            .await?;
        self.save(reply).await
    }
    pub async fn invalidate(&self) {
        *self.token.lock().await = None;
    }
    pub async fn logout(&self) -> Result<(), String> {
        let _flow = self.flow.lock().await;
        match credential()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("Could not delete saved login".into()),
        }
        self.invalidate().await;
        Ok(())
    }
    pub async fn login(
        &self,
        open: impl FnOnce(String) -> Result<(), String>,
    ) -> Result<(), String> {
        let cancellation = self.cancel.notified();
        let _flow = self
            .flow
            .try_lock()
            .map_err(|_| "A login or refresh is already running")?;
        let redirect = Url::parse(REDIRECT).map_err(|_| "Invalid configured redirect URI")?;
        if redirect.scheme() != "http"
            || redirect.host_str() != Some("127.0.0.1")
            || redirect.path() != "/callback"
        {
            return Err("Redirect must be an HTTP IPv4 loopback /callback URI".into());
        }
        let listener = TcpListener::bind(("127.0.0.1", redirect.port().unwrap_or(0))).await
            .map_err(|_| "Cannot bind Spotify callback port; close another Spotifolder instance or port-8888 service")?;
        let actual_redirect = format!(
            "http://127.0.0.1:{}/callback",
            listener
                .local_addr()
                .map_err(|_| "Callback address unavailable")?
                .port()
        );
        let verifier = random();
        let state = random();
        let code_challenge = challenge(&verifier);
        let mut authorize = Url::parse("https://accounts.spotify.com/authorize").unwrap();
        authorize.query_pairs_mut().extend_pairs([
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", actual_redirect.as_str()),
            ("scope", SCOPES),
            ("state", state.as_str()),
            ("code_challenge_method", "S256"),
            ("code_challenge", code_challenge.as_str()),
        ]);
        open(authorize.to_string())?;
        let callback = tokio::time::timeout(Duration::from_secs(300), async {
            loop {
                let (mut stream, _) = listener
                    .accept()
                    .await
                    .map_err(|_| "Callback listener failed")?;
                let mut bytes = Vec::new();
                let mut buf = [0u8; 1024];
                let read_result = tokio::time::timeout(Duration::from_secs(3), async {
                    while bytes.len() < 8192 {
                        let n = stream.read(&mut buf).await?;
                        if n == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buf[..n]);
                        if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Ok::<_, std::io::Error>(())
                })
                .await;
                if !matches!(read_result, Ok(Ok(()))) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                let mut request = text.lines().next().unwrap_or("").split_whitespace();
                let method = request.next().unwrap_or("");
                let target = request.next().unwrap_or("");
                let result = if method == "GET" {
                    callback_code(target, &state)
                } else {
                    Err("Expected GET".into())
                };
                let valid_state = Url::parse(&format!("http://127.0.0.1{target}"))
                    .ok()
                    .is_some_and(|u| {
                        u.path() == "/callback"
                            && u.query_pairs().any(|(k, v)| k == "state" && v == state)
                    });
                let body = if result.is_ok() {
                    "Login received. Return to Spotifolder to finish connecting."
                } else {
                    "Login callback rejected. Return to Spotifolder."
                };
                let status = if result.is_ok() {
                    "200 OK"
                } else {
                    "400 Bad Request"
                };
                let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    stream.write_all(response.as_bytes()),
                )
                .await;
                if result.is_ok() || valid_state {
                    return result;
                }
            }
        });
        let code = tokio::select! {result=callback=>result.map_err(|_|"Spotify login timed out after five minutes")??,_=cancellation=>return Err("Spotify sign in cancelled".into())};
        drop(listener);
        let reply = self
            .exchange(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &actual_redirect),
                ("client_id", CLIENT_ID),
                ("code_verifier", &verifier),
            ])
            .await?;
        self.save(reply).await?;
        Ok(())
    }
    pub fn cancel_login(&self) {
        self.cancel.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cached_token_works_during_browser_login() {
        let auth = Auth::new();
        *auth.token.lock().await = Some(Token {
            value: "test-only-token".into(),
            expires: Instant::now() + Duration::from_secs(3600),
        });
        let _browser_login = auth.flow.lock().await;
        let value = tokio::time::timeout(Duration::from_millis(50), auth.access_token())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(value, "test-only-token");
    }
    #[test]
    fn rfc_pkce_vector() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
    #[test]
    fn callback_guard() {
        assert!(callback_code("/callback?state=bad&code=a", "good").is_err());
        assert!(callback_code("/other?state=good&code=a", "good").is_err());
        assert!(callback_code("/callback?state=good&state=bad&code=a", "good").is_err());
        assert!(callback_code("/callback?state=good&error=access_denied", "good").is_err());
        assert_eq!(
            callback_code("/callback?state=good&code=a%2Bb", "good").unwrap(),
            "a+b"
        );
    }
}
