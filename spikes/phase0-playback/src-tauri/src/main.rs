#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use spotifolder_core::{
    auth::Auth,
    spotify::{Priority, Scheduler},
};
use std::{io::Write, sync::Arc, time::Instant};
use tauri::{Manager, WebviewUrl};
use tauri_plugin_opener::OpenerExt;
struct State {
    auth: Arc<Auth>,
    spotify: Scheduler,
    started: Instant,
    log: std::sync::Mutex<std::fs::File>,
}
#[tauri::command]
fn auth_status(state: tauri::State<'_, State>) -> bool {
    state.auth.has_login()
}
#[tauri::command]
async fn access_token(state: tauri::State<'_, State>) -> Result<String, String> {
    state.auth.access_token().await
}
#[tauri::command]
async fn login(app: tauri::AppHandle, state: tauri::State<'_, State>) -> Result<(), String> {
    state
        .auth
        .login(move |url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|_| "Cannot open system browser".into())
        })
        .await
}
#[tauri::command]
async fn logout(state: tauri::State<'_, State>) -> Result<(), String> {
    state.auth.logout().await
}
#[tauri::command]
async fn play(
    device: String,
    uris: Vec<String>,
    position: u64,
    offset: usize,
    state: tauri::State<'_, State>,
) -> Result<(), String> {
    if device.is_empty()
        || device.len() > 128
        || uris.is_empty()
        || uris.len() > 3
        || offset >= uris.len()
        || !uris.iter().all(|u| {
            u.strip_prefix("spotify:track:")
                .is_some_and(|id| id.len() == 22 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
        })
    {
        return Err("Enter one to three valid Spotify track URIs".into());
    }
    let query = vec![("device_id".into(), device.clone())];
    if position == 0 {
        state
            .spotify
            .request(
                Priority::Interactive,
                reqwest_method("PUT"),
                "/me/player",
                vec![],
                Some(serde_json::json!({"device_ids":[device],"play":false})),
            )
            .await?;
    }
    state.spotify.request(Priority::Interactive, reqwest_method("PUT"), "/me/player/play", query, Some(serde_json::json!({"uris":uris,"offset":{"position":offset},"position_ms":position}))).await?;
    Ok(())
}
fn reqwest_method(method: &str) -> spotifolder_core::spotify::Method {
    method.parse().unwrap()
}
#[tauri::command]
fn probe_event(kind: String, detail: String, state: tauri::State<'_, State>) -> Result<(), String> {
    let allowed = [
        "first_paint",
        "sdk_ready",
        "sdk_error",
        "state",
        "csp",
        "play_latency",
        "reissue",
        "connection",
        "action_latency",
        "watchdog",
    ];
    if !allowed.contains(&kind.as_str()) || detail.len() > 1024 {
        return Err("Invalid probe event".into());
    }
    // The frontend supplies structured diagnostic summaries, never credentials or URLs with queries.
    if detail.contains("access_token")
        || detail.contains("refresh_token")
        || detail.contains("code=")
        || detail.contains("Bearer ")
    {
        return Err("Sensitive log rejected".into());
    }
    let line = serde_json::json!({"elapsed_ms":state.started.elapsed().as_millis(),"kind":kind,"detail":detail});
    let mut file = state.log.lock().map_err(|_| "Log lock unavailable")?;
    writeln!(file, "{line}").map_err(|_| "Cannot write diagnostic log".to_string())
}
#[tauri::command]
fn open_track(app: tauri::AppHandle, id: String) -> Result<(), String> {
    if id.len() != 22 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Invalid track ID".into());
    }
    app.opener()
        .open_url(format!("https://open.spotify.com/track/{id}"), None::<&str>)
        .map_err(|_| "Cannot open Spotify link".into())
}
fn main() {
    let started = Instant::now();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let folder = spotifolder_core::data_dir().join("logs");
            std::fs::create_dir_all(&folder)?;
            let path = folder.join("phase0-playback.jsonl");
            if path.metadata().is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
                for i in (1..3).rev() {
                    let _ = std::fs::rename(
                        folder.join(format!("phase0-playback.{i}.jsonl")),
                        folder.join(format!("phase0-playback.{}.jsonl", i + 1)),
                    );
                }
                let _ = std::fs::rename(&path, folder.join("phase0-playback.1.jsonl"));
            }
            let log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            let auth = Auth::new();
            let spotify = Scheduler::new(auth.clone());
            app.manage(State {
                auth,
                spotify,
                started,
                log: std::sync::Mutex::new(log),
            });
            let window =
                tauri::WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("Spotifolder · Phase 0 Playback")
                    .inner_size(920., 880.)
                    .on_navigation(|url| {
                        (url.scheme() == "http"
                            && url.host_str() == Some("127.0.0.1")
                            && url.port() == Some(1420))
                            || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
                            || (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                    })
                    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                    .devtools(cfg!(debug_assertions))
                    .build()?;
            window.with_webview(|view| {
                use windows_core::Interface;
                // Restrict native WebView2 controls, including keyboard accelerators in release.
                unsafe {
                    if let Ok(core) = view.controller().CoreWebView2() {
                        if let Ok(settings) = core.Settings() {
                            let _ = settings.SetAreDefaultContextMenusEnabled(false);
                            if !cfg!(debug_assertions) {
                                let _ = settings.SetAreDevToolsEnabled(false);
                                if let Ok(settings3) = settings.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3>() {
                                    let _ = settings3.SetAreBrowserAcceleratorKeysEnabled(false);
                                }
                            }
                        }
                    }
                }
            })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            auth_status,
            access_token,
            login,
            logout,
            play,
            probe_event,
            open_track
        ])
        .run(tauri::generate_context!())
        .expect("Spotifolder startup failed");
}
