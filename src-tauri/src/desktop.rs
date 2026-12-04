use spotifolder_core::{
    auth::Auth,
    db::Db,
    error::{AppError, Result},
    history::Recorder,
    library::Library,
    perf::Perf,
    queue::{valid_id, Queue, Repeat, Track},
    spotify::{client::Client, Scheduler},
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use tauri::{Emitter, Manager, WebviewUrl};
use tauri_plugin_opener::OpenerExt;
struct State {
    offline: bool,
    auth: Arc<Auth>,
    library: Library,
    playback: Mutex<serde_json::Value>,
    client: Client,
    db: Db,
    queue: tokio::sync::Mutex<Queue>,
    recorder: Mutex<Recorder>,
    device: Mutex<Option<String>>,
    player: Mutex<Option<PlayerState>>,
    position_at: Mutex<Instant>,
    awaiting: Mutex<Option<(String, u64, Instant)>>,
    perf: Perf,
    radio: Mutex<spotifolder_core::radio::service::Session>,
    radio_provider: tokio::sync::Mutex<spotifolder_core::lastfm::LastFm>,
    radio_job: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    media_enabled: Mutex<bool>,
    close_to_tray: Mutex<bool>,
    windows_notice: Mutex<Option<String>>,
    undo: Mutex<Option<Queue>>,
    mini: Mutex<Option<Bounds>>,
}
type Bounds = (tauri::PhysicalPosition<i32>, tauri::PhysicalSize<u32>, bool);
#[derive(Clone, serde::Deserialize)]
struct PlayerState {
    track: Track,
    position: u64,
    paused: bool,
    loading: bool,
    rollover: bool,
    #[serde(default)]
    ended: bool,
    #[serde(default)]
    step: Option<String>,
    #[serde(default)]
    linked_from: Option<String>,
}
fn persist(s: &State, q: &Queue) -> Result<()> {
    s.db.set(
        "queue",
        &serde_json::to_string(q).map_err(|_| AppError::from("Cannot serialize queue"))?,
    )?;
    Ok(())
}
fn emit(app: &tauri::AppHandle, q: &Queue) {
    let _ = app.emit("queue_changed", q);
}
fn save_position(s: &State, q: &Queue, saved: &mut String) {
    let Some(current) = &q.current else {
        return;
    };
    let playing = s
        .player
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|p| p.track.id == current.track.id);
    if !playing {
        return;
    }
    let value = format!("{}:{}", current.track.id, current_position(s));
    if *saved != value && s.db.set("resume_position", &value).is_ok() {
        *saved = value;
    }
}
fn resume_position(s: &State, q: &Queue) -> u64 {
    if s.player.lock().unwrap().is_some() {
        return current_position(s);
    }
    let saved =
        s.db.setting("resume_position")
            .ok()
            .flatten()
            .unwrap_or_default();
    match (saved.split_once(':'), &q.current) {
        (Some((id, pos)), Some(e)) if e.track.id == id => pos.parse().unwrap_or(0),
        _ => 0,
    }
}
fn current_position(s: &State) -> u64 {
    let player = s.player.lock().unwrap();
    player.as_ref().map_or(0, |p| {
        let elapsed = if p.paused || p.loading {
            0
        } else {
            s.position_at.lock().unwrap().elapsed().as_millis() as u64
        };
        p.position.saturating_add(elapsed).min(p.track.duration_ms)
    })
}
async fn issue(s: &State, q: &mut Queue, position: u64, transfer: bool) -> Result<()> {
    let device = s
        .device
        .lock()
        .map_err(|_| AppError::from("Device unavailable"))?
        .clone()
        .ok_or_else(|| AppError::from("Connect the player first"))?;
    let mut next = q.clone();
    next.build_window();
    let uris = next.window.iter().map(|e| e.track.uri()).collect();
    s.client
        .issue(
            &device,
            uris,
            position,
            transfer,
            if next.repeat == Repeat::One {
                "track"
            } else {
                "off"
            },
        )
        .await?;
    if let Some(e) = &next.current {
        *s.awaiting.lock().unwrap() = Some((e.track.id.clone(), position, Instant::now()));
    }
    *s.playback.lock().unwrap() = serde_json::json!({"mode":"local"});
    *q = next;
    persist(s, q)?;
    s.perf.mark("window_reissue", position as f64).ok();
    if s.player
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|p| !p.paused && !p.ended)
    {
        s.perf.mark("reissue_while_playing", 1.).ok();
    }
    Ok(())
}
async fn pause(s: &State) -> Result<()> {
    let device = s.device.lock().unwrap().clone();
    if let Some(d) = device {
        s.client
            .scheduler
            .request(
                spotifolder_core::spotify::Priority::Playback,
                spotifolder_core::spotify::Method::PUT,
                "/me/player/pause",
                vec![("device_id".into(), d)],
                None,
            )
            .await?;
    }
    Ok(())
}
#[tauri::command]
fn auth_status(s: tauri::State<State>) -> bool {
    !s.offline && s.auth.has_login()
}
#[tauri::command]
async fn access_token(s: tauri::State<'_, State>) -> Result<String> {
    if s.offline {
        return Err("Offline mode: player connection is disabled.".into());
    }
    Ok(s.auth.access_token().await?)
}
#[tauri::command]
async fn login(app: tauri::AppHandle, s: tauri::State<'_, State>) -> Result<()> {
    if s.offline {
        return Err("Restart without --offline to sign in.".into());
    }
    s.auth
        .login(move |url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|_| "Cannot open login browser".into())
        })
        .await?;
    s.library.reset_sync();
    s.db.set(
        "auth_granted_at",
        &spotifolder_core::lastfm::now_ms().to_string(),
    )?;
    Ok(())
}
#[tauri::command]
async fn logout(s: tauri::State<'_, State>) -> Result<()> {
    s.auth.cancel_login();
    s.auth.logout().await?;
    s.recorder
        .lock()
        .map_err(|_| AppError::from("History unavailable"))?
        .close(&s.db, "stopped")?;
    stop_radio(&s, None);
    *s.device.lock().unwrap() = None;
    Ok(())
}
#[tauri::command]
fn cancel_login(s: tauri::State<State>) {
    s.auth.cancel_login();
}
#[tauri::command]
async fn bootstrap(s: tauri::State<'_, State>) -> Result<serde_json::Value> {
    Ok(
        serde_json::json!({"queue":*s.queue.lock().await,"volume":s.db.setting("volume")?.and_then(|v|v.parse::<f64>().ok()).unwrap_or(0.5),"view":s.db.setting("last_view")?.unwrap_or("library".into()),"offline":s.offline,"auth_granted_at":s.db.setting("auth_granted_at")?.and_then(|v|v.parse::<i64>().ok())}),
    )
}
#[tauri::command]
fn device_ready(id: Option<String>, s: tauri::State<State>) -> Result<()> {
    if id.as_ref().is_some_and(|v| v.is_empty() || v.len() > 128) {
        return Err("Invalid device".into());
    }
    *s.device
        .lock()
        .map_err(|_| AppError::from("Device lock failed"))? = id;
    Ok(())
}
#[tauri::command]
async fn load_tracks(
    ids: Vec<String>,
    album: bool,
    mode: String,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    if ids.is_empty()
        || ids.len() > 100
        || !ids.iter().all(|id| valid_id(id))
        || !["replace", "append", "next", "enqueue"].contains(&mode.as_str())
        || album && ids.len() != 1
    {
        return Err("Enter up to 100 valid Spotify track links, or one album".into());
    }
    if mode != "replace" && mode != "enqueue" && s.playback.lock().unwrap()["mode"] != "local" {
        return Err("The Spotify context queue is read-only".into());
    }
    let mut tracks = Vec::new();
    if album {
        tracks = s.client.album(&ids[0]).await?;
    } else {
        for id in ids {
            tracks.push(s.client.track(&id).await?);
        }
    }
    s.db.tracks(tracks.clone())?;
    if mode == "enqueue" {
        return play_rows(tracks, "enqueue", "search", &app, &s).await;
    }
    let mut q = s.queue.lock().await;
    let mut next = q.clone();
    if mode == "replace" {
        next.replace(tracks);
        stop_radio(&s, Some(&app));
        next.source = Some(if album { "album" } else { "search" }.into());
        issue(&s, &mut next, 0, true).await?;
        s.recorder.lock().unwrap().close(&s.db, "skipped")?;
    } else {
        next.append(tracks, mode == "next");
        let position = current_position(&s);
        let near =
            s.player.lock().unwrap().as_ref().is_some_and(|p| {
                !p.paused && p.track.duration_ms.saturating_sub(position) <= 10000
            });
        if mode == "next" && near {
            issue(&s, &mut next, position, false).await?;
        }
    }
    persist(&s, &next)?;
    *q = next;
    emit(&app, &q);
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    Ok(())
}
#[tauri::command]
async fn queue_action(
    action: String,
    key: Option<u64>,
    delta: Option<i32>,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    let mut q = s.queue.lock().await;
    if s.playback.lock().unwrap()["mode"] != "local" && action != "resume" {
        return Err(
            "This queue is read-only. Choose music from your library to start a local queue."
                .into(),
        );
    }
    let mut next = q.clone();
    match action.as_str() {
        "remove" => next.remove(key.ok_or_else(|| AppError::from("Select a track"))?),
        "move" => next.move_by(
            key.ok_or_else(|| AppError::from("Select a track"))?,
            delta.unwrap_or(0).clamp(-1, 1),
        ),
        "clear" => {
            stop_radio(&s, Some(&app));
            next.clear();
        }
        "top" => {
            let to_front = -(next.upcoming.len() as i32);
            next.move_by(
                key.ok_or_else(|| AppError::from("Select a track"))?,
                to_front,
            )
        }
        "undo" => {
            let snapshot = s
                .undo
                .lock()
                .unwrap()
                .take()
                .filter(|u| {
                    u.current.as_ref().map(|e| e.key) == next.current.as_ref().map(|e| e.key)
                })
                .ok_or_else(|| AppError::from("Nothing to undo"))?;
            let (window, cursor) = (next.window.clone(), next.window_cursor);
            next = snapshot;
            next.window = window;
            next.window_cursor = cursor;
            next.dirty = true;
        }
        "shuffle" => next.toggle_shuffle(),
        "repeat" => {
            next.repeat = match next.repeat {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            };
            let device = s.device.lock().unwrap().clone();
            if let Some(d) = device {
                s.client
                    .scheduler
                    .request(
                        spotifolder_core::spotify::Priority::Playback,
                        spotifolder_core::spotify::Method::PUT,
                        "/me/player/repeat",
                        vec![
                            ("device_id".into(), d),
                            (
                                "state".into(),
                                if next.repeat == Repeat::One {
                                    "track"
                                } else {
                                    "off"
                                }
                                .into(),
                            ),
                        ],
                        None,
                    )
                    .await?;
            }
        }
        "play" => {
            if !next.select(key.ok_or_else(|| AppError::from("Select a track"))?) {
                return Err("Track is no longer in the queue".into());
            }
            issue(&s, &mut next, 0, true).await?;
            s.recorder.lock().unwrap().close(&s.db, "skipped")?;
        }
        "resume" => {
            let pos = resume_position(&s, &next);
            issue(&s, &mut next, pos, true).await?;
        }
        "next" => {
            if !next.advance() {
                return Err("End of queue".into());
            }
            issue(&s, &mut next, 0, false).await?;
            s.recorder.lock().unwrap().close(&s.db, "skipped")?;
        }
        "previous" => {
            if !next.previous() {
                return Err("No previous track".into());
            }
            issue(&s, &mut next, 0, false).await?;
            s.recorder.lock().unwrap().close(&s.db, "skipped")?;
        }
        _ => return Err("Unknown queue action".into()),
    }
    persist(&s, &next)?;
    if ["remove", "move", "top", "clear"].contains(&action.as_str()) {
        *s.undo.lock().unwrap() = Some(q.clone());
    }
    *q = next;
    emit(&app, &q);
    maybe_refill(&app, &s, &q);
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    Ok(())
}
#[tauri::command]
async fn step(direction: String, s: tauri::State<'_, State>) -> Result<bool> {
    s.recorder.lock().unwrap().skip();
    let q = s.queue.lock().await;
    if s.awaiting.lock().unwrap().is_some() {
        return Ok(false);
    }
    if s.playback.lock().unwrap()["mode"] != "local" {
        return Ok(true);
    }
    Ok(match direction.as_str() {
        "next" => q.window_cursor + 1 < q.window.len(),
        "previous" => q.window_cursor > 0,
        _ => return Err("Invalid direction".into()),
    })
}
#[tauri::command]
async fn report_player_state(
    value: PlayerState,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    if !valid_id(&value.track.id) || value.position > value.track.duration_ms.saturating_add(10000)
    {
        return Err("Invalid player state".into());
    }
    if value.loading {
        return Ok(());
    }
    let mut q = s.queue.lock().await;
    let identity = value
        .linked_from
        .clone()
        .filter(|id| valid_id(id))
        .unwrap_or_else(|| value.track.id.clone());
    {
        let mut awaiting = s.awaiting.lock().unwrap();
        if let Some((id, position, since)) = &*awaiting {
            if since.elapsed().as_secs() < 5
                && ((value.track.id != *id && identity != *id)
                    || value.position.abs_diff(*position)
                        > 5000 + since.elapsed().as_millis() as u64)
            {
                return Ok(());
            }
            *awaiting = None;
        }
    }
    let mode = s.playback.lock().unwrap()["mode"]
        .as_str()
        .unwrap_or("local")
        .to_string();
    if mode != "local"
        || (!q.window.is_empty()
            && !q
                .window
                .iter()
                .any(|e| e.track.id == value.track.id || e.track.id == identity))
    {
        if mode != "external" {
            *s.playback.lock().unwrap() =
                serde_json::json!({"mode":"external","name":"Spotify playback"});
        }
        let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
        stop_radio(&s, Some(&app));
        let mut recorder = s.recorder.lock().unwrap();
        recorder.set_session(None);
        recorder.set_source("external");
        recorder.observe(
            &s.db,
            value.track.clone(),
            value.position,
            value.paused,
            value.rollover || value.step.is_some(),
        )?;
        if value.ended {
            recorder.close(&s.db, "completed")?;
        }
        *s.player.lock().unwrap() = Some(value);
        *s.position_at.lock().unwrap() = Instant::now();
        return Ok(());
    }
    let mut value = value;
    if q.window.iter().any(|e| e.track.id == identity) {
        value.track.id = identity;
    }
    if value.ended
        && q.current
            .as_ref()
            .is_some_and(|e| e.track.id == value.track.id)
    {
        s.recorder.lock().unwrap().close(&s.db, "completed")?;
        *s.player.lock().unwrap() = Some(value.clone());
        *s.position_at.lock().unwrap() = Instant::now();
        maybe_refill(&app, &s, &q);
        if !q.upcoming.is_empty() || q.repeat == Repeat::All {
            let mut next = q.clone();
            next.advance();
            issue(&s, &mut next, 0, false).await?;
            *q = next;
            emit(&app, &q);
        }
        return Ok(());
    }
    let current = q
        .current
        .as_ref()
        .is_some_and(|e| e.track.id == value.track.id);
    let rollover =
        (value.rollover && q.repeat != Repeat::One) || value.step.as_deref() == Some("next");
    let changed = if value.step.as_deref() == Some("previous") {
        q.previous()
    } else {
        q.observe(&value.track.id, rollover)
    };
    if !current && !changed {
        return Ok(());
    }
    if changed
        && q.current
            .as_ref()
            .is_none_or(|e| e.track.id != value.track.id)
    {
        if q.current.is_some() {
            issue(&s, &mut q, 0, false).await?;
        } else {
            let d = s.device.lock().unwrap().clone();
            if let Some(d) = d {
                s.client
                    .scheduler
                    .request(
                        spotifolder_core::spotify::Priority::Playback,
                        spotifolder_core::spotify::Method::PUT,
                        "/me/player/pause",
                        vec![("device_id".into(), d)],
                        None,
                    )
                    .await?;
                s.recorder.lock().unwrap().close(&s.db, "completed")?;
            }
        }
        persist(&s, &q)?;
        emit(&app, &q);
        return Ok(());
    }
    let track = q
        .current
        .as_ref()
        .map_or_else(|| value.track.clone(), |e| e.track.clone());
    {
        let mut recorder = s.recorder.lock().unwrap();
        let session = q.current.as_ref().and_then(|e| e.radio_session_id);
        recorder.set_source(if session.is_some() {
            "radio"
        } else if q.source.as_deref() == Some("radio") {
            "search"
        } else {
            q.source.as_deref().unwrap_or("local")
        });
        recorder.set_session(session);
    }
    s.recorder.lock().unwrap().observe(
        &s.db,
        track,
        value.position,
        value.paused,
        value.rollover || value.step.is_some(),
    )?;
    maybe_refill(&app, &s, &q);
    *s.player.lock().unwrap() = Some(value.clone());
    *s.position_at.lock().unwrap() = Instant::now();
    if changed {
        if q.needs_reissue() || q.needs_refill() {
            issue(&s, &mut q, value.position, false).await?;
            if value.paused {
                pause(&s).await?;
            }
        }
        persist(&s, &q)?;
        emit(&app, &q);
    }
    Ok(())
}
#[tauri::command]
async fn liked(id: String, app: tauri::AppHandle, s: tauri::State<'_, State>) -> Result<bool> {
    let liked = s.client.liked(&id).await?;
    if s.db.liked(&id)? != liked {
        s.db.like(&id, liked)?;
        let _ = app.emit("library_updated", ());
    }
    Ok(liked)
}
#[tauri::command]
async fn like(
    id: String,
    liked: bool,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    s.client.like(&id, liked).await?;
    s.db.like(&id, liked)?;
    let _ = app.emit("library_updated", ());
    Ok(())
}
#[tauri::command]
fn setting(key: String, value: String, s: tauri::State<State>) -> Result<()> {
    let valid = match key.as_str() {
        "volume" => value
            .parse::<f64>()
            .is_ok_and(|v| v.is_finite() && (0.0..=1.0).contains(&v)),
        "last_view" => {
            ["library", "queue", "radio", "history", "settings", "now"].contains(&value.as_str())
        }
        _ => false,
    };
    if !valid {
        return Err("Invalid preference".into());
    }
    s.db.set(&key, &value)?;
    Ok(())
}
const MEDIA_KEYS: [&str; 3] = ["MediaPlayPause", "MediaTrackNext", "MediaTrackPrevious"];
fn set_media_keys(app: &tauri::AppHandle, enabled: bool) -> Result<()> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let s = app.state::<State>();
    let mut current = s.media_enabled.lock().unwrap();
    if *current == enabled {
        return Ok(());
    }
    let manager = app.global_shortcut();
    if enabled {
        let mut registered = Vec::new();
        for key in MEDIA_KEYS {
            if manager.register(key).is_err() {
                for key in registered {
                    let _ = manager.unregister(key);
                }
                return Err(
                    "Media keys are unavailable or used by another app. They remain off.".into(),
                );
            }
            registered.push(key);
        }
    } else {
        manager
            .unregister_multiple(MEDIA_KEYS)
            .map_err(|_| AppError::from("Cannot release media keys"))?;
    }
    *current = enabled;
    Ok(())
}
fn set_tray(app: &tauri::AppHandle, enabled: bool) -> Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let s = app.state::<State>();
    let mut current = s.close_to_tray.lock().unwrap();
    if *current == enabled {
        return Ok(());
    }
    if !enabled {
        let _ = app.remove_tray_by_id("main");
        *current = false;
        return Ok(());
    }
    let failed = |_| AppError::from("Cannot create the tray icon");
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "toggle", "Play/Pause", true, None::<&str>).map_err(failed)?,
            &MenuItem::with_id(app, "next", "Next", true, None::<&str>).map_err(failed)?,
            &MenuItem::with_id(app, "show", "Show", true, None::<&str>).map_err(failed)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>).map_err(failed)?,
        ],
    )
    .map_err(failed)?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Spotifolder")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" | "next" => {
                let _ = app.emit("media_action", event.id().as_ref());
            }
            "show" => show_main(app),
            "quit" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = set_mini(&w, &app.state::<State>(), false);
                }
                app.exit(0)
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app).map_err(failed)?;
    *current = true;
    Ok(())
}
fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        low_memory(&w, false);
    }
}
#[tauri::command]
fn windows_preferences(s: tauri::State<State>) -> Result<serde_json::Value> {
    let startup = spotifolder_core::windows_prefs::startup_value()?;
    Ok(
        serde_json::json!({"media_keys":*s.media_enabled.lock().unwrap(),"close_to_tray":*s.close_to_tray.lock().unwrap(),"start_with_windows":startup.is_some(),"notice":s.windows_notice.lock().unwrap().clone()}),
    )
}
#[tauri::command]
fn windows_preference(
    key: String,
    enabled: bool,
    app: tauri::AppHandle,
    s: tauri::State<State>,
) -> Result<serde_json::Value> {
    match key.as_str() {
        "media_keys" => {
            let before = *s.media_enabled.lock().unwrap();
            set_media_keys(&app, enabled)?;
            if let Err(error) = s.db.set("media_keys", &enabled.to_string()) {
                let _ = set_media_keys(&app, before);
                return Err(error.into());
            }
        }
        "close_to_tray" => {
            let before = *s.close_to_tray.lock().unwrap();
            set_tray(&app, enabled)?;
            if let Err(error) = s.db.set("close_to_tray", &enabled.to_string()) {
                let _ = set_tray(&app, before);
                return Err(error.into());
            }
        }
        "start_with_windows" => spotifolder_core::windows_prefs::set_startup(enabled)?,
        _ => return Err("Invalid Windows preference".into()),
    }
    *s.windows_notice.lock().unwrap() = None;
    windows_preferences(s)
}
#[tauri::command]
fn mini_player(
    enabled: bool,
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
) -> Result<bool> {
    set_mini(&window, &s, enabled).map_err(|_| AppError::from("Cannot resize the window"))?;
    Ok(s.mini.lock().unwrap().is_some())
}
fn set_mini(window: &tauri::WebviewWindow, s: &State, enabled: bool) -> tauri::Result<()> {
    let mut mini = s.mini.lock().unwrap();
    if enabled == mini.is_some() {
        return Ok(());
    }
    if enabled {
        if window.is_fullscreen()? {
            window.set_fullscreen(false)?;
        }
        let maximized = window.is_maximized()?;
        if maximized {
            window.unmaximize()?;
        }
        *mini = Some((window.outer_position()?, window.inner_size()?, maximized));
        window.set_decorations(false)?;
        window.set_min_size(Some(tauri::LogicalSize::new(300., 80.)))?;
        window.set_size(tauri::LogicalSize::new(360., 96.))?;
        window.set_resizable(false)?;
        window.set_maximizable(false)?;
        window.set_always_on_top(true)?;
    } else if let Some((position, size, maximized)) = mini.take() {
        window.set_always_on_top(false)?;
        window.set_resizable(true)?;
        window.set_maximizable(true)?;
        window.set_decorations(true)?;
        window.set_min_size(Some(tauri::LogicalSize::new(820., 560.)))?;
        window.set_size(size)?;
        window.set_position(position)?;
        if maximized {
            window.maximize()?;
        }
    }
    Ok(())
}
#[tauri::command]
fn history(s: tauri::State<State>) -> Result<serde_json::Value> {
    let rows=s.db.read(|c|{let mut st=c.prepare("SELECT e.id,COALESCE(t.name,e.track_id),COALESCE(t.artists_display,''),e.started_at,e.played_ms,e.duration_ms,e.end_reason FROM play_event e LEFT JOIN track t ON t.id=e.track_id ORDER BY e.started_at DESC LIMIT 100")?;let rows=st.query_map([],|r|Ok(serde_json::json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"artists":r.get::<_,String>(2)?,"started_at":r.get::<_,i64>(3)?,"played_ms":r.get::<_,i64>(4)?,"duration_ms":r.get::<_,i64>(5)?,"end_reason":r.get::<_,String>(6)?})))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
    Ok(serde_json::json!(rows))
}
#[tauri::command]
fn diagnostics(s: tauri::State<State>) -> Result<serde_json::Value> {
    Ok(
        serde_json::json!({"requests":s.client.scheduler.diagnostics(),"caches":s.library.diagnostics(),"history_rows":s.db.read(|c|c.query_row("SELECT COUNT(*) FROM play_event",[],|r|r.get::<_,i64>(0)))?,"db":"WAL · schema 1 · single writer"}),
    )
}
#[tauri::command]
fn mark(name: String, value: f64, s: tauri::State<State>) -> Result<()> {
    s.perf.mark(&name, value)?;
    if name == "first_paint" {
        s.perf
            .mark("requests_at_first_paint", s.client.scheduler.calls() as f64)?;
    }
    Ok(())
}
#[tauri::command]
fn open_track(id: String, app: tauri::AppHandle) -> Result<()> {
    if !valid_id(&id) {
        return Err("Invalid track ID".into());
    }
    app.opener()
        .open_url(format!("https://open.spotify.com/track/{id}"), None::<&str>)
        .map_err(|_| "Cannot open Spotify".into())
}
#[tauri::command]
fn album_artwork(id: String, s: tauri::State<State>) -> Result<Option<String>> {
    if !valid_id(&id) {
        return Err("Invalid album ID".into());
    }
    Ok(s.db.setting(&format!("album_artwork:{id}"))?)
}
#[tauri::command]
fn library_snapshot(s: tauri::State<State>) -> Result<serde_json::Value> {
    Ok(s.library.snapshot()?)
}
#[tauri::command]
async fn library_sync(app: tauri::AppHandle, s: tauri::State<'_, State>) -> Result<()> {
    if s.library.sync().await? {
        let _ = app.emit("library_updated", ());
    }
    Ok(())
}
#[tauri::command]
fn local_search(query: String, s: tauri::State<State>) -> Result<serde_json::Value> {
    Ok(s.library.local_search(&query)?)
}
#[tauri::command]
async fn search(query: String, s: tauri::State<'_, State>) -> Result<serde_json::Value> {
    Ok(s.library.search(&query).await?)
}
#[tauri::command]
fn collection_cached(
    kind: String,
    id: String,
    s: tauri::State<State>,
) -> Result<serde_json::Value> {
    Ok(s.library.cached_collection(&kind, &id)?)
}
#[tauri::command]
async fn collection(
    kind: String,
    id: String,
    s: tauri::State<'_, State>,
) -> Result<serde_json::Value> {
    Ok(s.library.collection(&kind, &id).await?)
}
#[tauri::command]
async fn artist(id: String, s: tauri::State<'_, State>) -> Result<serde_json::Value> {
    Ok(s.library.artist(&id).await?)
}
async fn enqueue_external(id: &str, s: &State) -> Result<()> {
    use spotifolder_core::spotify::{Method, Priority};
    // Serialise explicit additions. Do not transfer, replace or start playback.
    let _queue_guard = s.queue.lock().await;
    s.client
        .scheduler
        .request(
            Priority::Interactive,
            Method::POST,
            "/me/player/queue",
            vec![("uri".into(), format!("spotify:track:{id}"))],
            None,
        )
        .await?;
    Ok(())
}
async fn play_rows(
    tracks: Vec<Track>,
    mode: &str,
    source: &str,
    app: &tauri::AppHandle,
    s: &State,
) -> Result<()> {
    if tracks.is_empty() {
        return Err("No playable tracks".into());
    }
    if !["replace", "append", "next", "shuffle", "enqueue"].contains(&mode) {
        return Err("Invalid queue operation".into());
    }
    if (mode == "append" || mode == "next") && s.playback.lock().unwrap()["mode"] != "local" {
        return Err("The Spotify context queue is read-only".into());
    }
    if mode == "enqueue" && s.playback.lock().unwrap()["mode"] != "local" {
        if tracks.len() != 1 {
            return Err("Add one song at a time to the active Spotify device queue".into());
        }
        return enqueue_external(&tracks[0].id, s).await;
    }
    let mut q = s.queue.lock().await;
    let mut next = q.clone();
    if mode == "replace" || mode == "shuffle" {
        next.shuffle = mode == "shuffle";
        next.replace(tracks);
        stop_radio(s, Some(app));
        next.source = Some(source.to_string());
        issue(s, &mut next, 0, true).await?;
        s.recorder.lock().unwrap().close(&s.db, "skipped")?;
    } else if mode == "enqueue" {
        next.enqueue(tracks);
    } else {
        next.append(tracks, mode == "next");
    }
    persist(s, &next)?;
    *q = next;
    emit(app, &q);
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    Ok(())
}
#[tauri::command]
async fn play_collection(
    kind: String,
    id: String,
    start: usize,
    mode: String,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    s.library.collection(&kind, &id).await?;
    let tracks = s.library.tracks(&kind, &id)?;
    if start >= tracks.len() {
        return Err("Select a playable track".into());
    }
    play_rows(
        tracks.into_iter().skip(start).collect(),
        &mode,
        &kind,
        &app,
        &s,
    )
    .await
}
#[tauri::command]
async fn play_cached_tracks(
    ids: Vec<String>,
    mode: String,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    if ids.is_empty() || ids.len() > 100 || !ids.iter().all(|id| valid_id(id)) {
        return Err("Invalid tracks".into());
    }
    if mode == "enqueue" && s.playback.lock().unwrap()["mode"] != "local" {
        if ids.len() != 1 {
            return Err("Add one song at a time to the active Spotify device queue".into());
        }
        return enqueue_external(&ids[0], &s).await;
    }
    let mut tracks = Vec::new();
    for id in ids {
        tracks.push(match s.db.track(&id)? {
            Some(t) => t,
            None => s.client.track(&id).await?,
        });
    }
    s.db.tracks(tracks.clone())?;
    play_rows(tracks, &mode, "search", &app, &s).await
}
#[tauri::command]
async fn play_context(
    id: String,
    name: String,
    shuffle: bool,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    if !valid_id(&id) {
        return Err("Invalid playlist".into());
    }
    let _queue_guard = s.queue.lock().await;
    let device = s
        .device
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| AppError::from("Connect the player first"))?;
    let api = &s.client.scheduler;
    use spotifolder_core::spotify::{Method, Priority};
    api.request(
        Priority::Interactive,
        Method::PUT,
        "/me/player",
        vec![],
        Some(serde_json::json!({"device_ids":[device],"play":false})),
    )
    .await?;
    api.request(
        Priority::Interactive,
        Method::PUT,
        "/me/player/shuffle",
        vec![
            ("device_id".into(), device.clone()),
            ("state".into(), shuffle.to_string()),
        ],
        None,
    )
    .await?;
    *s.awaiting.lock().unwrap() = None;
    let before = s.playback.lock().unwrap().clone();
    *s.playback.lock().unwrap() = serde_json::json!({"mode":"external","name":name,"context_uri":format!("spotify:playlist:{id}")});
    if let Err(e) = api
        .request(
            Priority::Interactive,
            Method::PUT,
            "/me/player/play",
            vec![("device_id".into(), device)],
            Some(serde_json::json!({"context_uri":format!("spotify:playlist:{id}")})),
        )
        .await
    {
        *s.playback.lock().unwrap() = before;
        return Err(e.into());
    }
    stop_radio(&s, Some(&app));
    s.recorder.lock().unwrap().close(&s.db, "stopped")?;
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    Ok(())
}
#[tauri::command]
async fn focus_player(
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<serde_json::Value> {
    use spotifolder_core::spotify::{Method, Priority};
    let v = s
        .client
        .scheduler
        .request(Priority::Playback, Method::GET, "/me/player", vec![], None)
        .await?;
    let device = s.device.lock().unwrap().clone();
    if v["device"]["is_active"].as_bool() == Some(true)
        && v["device"]["id"].as_str() != device.as_deref()
    {
        stop_radio(&s, Some(&app));
        *s.playback.lock().unwrap() = serde_json::json!({"mode":"remote","name":v["device"]["name"],"track":v["item"]["name"]});
        s.recorder.lock().unwrap().close(&s.db, "stopped")?;
    }
    let mode = s.playback.lock().unwrap().clone();
    let _ = app.emit("playback_mode", &mode);
    Ok(mode)
}
#[tauri::command]
async fn external_queue(s: tauri::State<'_, State>) -> Result<Vec<Track>> {
    use spotifolder_core::spotify::{Method, Priority};
    let v = s
        .client
        .scheduler
        .request(
            Priority::Interactive,
            Method::GET,
            "/me/player/queue",
            vec![],
            None,
        )
        .await?;
    Ok(v["queue"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| spotifolder_core::spotify::client::track(v, &v["album"]).ok())
                .take(100)
                .collect()
        })
        .unwrap_or_default())
}
#[tauri::command]
async fn transfer_here(app: tauri::AppHandle, s: tauri::State<'_, State>) -> Result<()> {
    let _queue_guard = s.queue.lock().await;
    let device = s
        .device
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| AppError::from("Connect the player first"))?;
    s.client
        .scheduler
        .request(
            spotifolder_core::spotify::Priority::Interactive,
            spotifolder_core::spotify::Method::PUT,
            "/me/player",
            vec![],
            Some(serde_json::json!({"device_ids":[device],"play":true})),
        )
        .await?;
    stop_radio(&s, Some(&app));
    *s.awaiting.lock().unwrap() = None;
    *s.playback.lock().unwrap() =
        serde_json::json!({"mode":"external","name":"Transferred Spotify playback"});
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    Ok(())
}
#[tauri::command]
fn open_resource(kind: String, id: String, app: tauri::AppHandle) -> Result<()> {
    if !valid_id(&id) || !["track", "playlist", "album", "artist"].contains(&kind.as_str()) {
        return Err("Invalid Spotify resource".into());
    }
    app.opener()
        .open_url(
            format!("https://open.spotify.com/{kind}/{id}"),
            None::<&str>,
        )
        .map_err(|_| AppError::from("Cannot open Spotify"))
}
fn stop_radio(s: &State, app: Option<&tauri::AppHandle>) {
    if let Some(job) = s.radio_job.lock().unwrap().take() {
        job.abort();
    }
    let mut radio = s.radio.lock().unwrap();
    radio.stop();
    let _ = s.db.unset(spotifolder_core::radio::service::STATION_KEY);
    if let Some(app) = app {
        let _ = app.emit("radio_status", &radio.status);
    }
}
fn radio_snapshot_impl(s: &State) -> Result<spotifolder_core::radio::service::Status> {
    let mut status = s.radio.lock().unwrap().status.clone();
    if let Some(id) = status.session {
        let (ended,early)=s.db.read(|c|c.query_row("SELECT COUNT(*),COALESCE(SUM(end_reason='skipped' AND played_ms<30000),0) FROM play_event WHERE radio_session_id=? AND end_reason IN ('completed','skipped')",[id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?))))?;
        status.metrics["ended_plays"] = serde_json::json!(ended);
        status.metrics["early_skips"] = serde_json::json!(early);
        status.metrics["early_skip_rate"] = if ended > 0 {
            serde_json::json!(early as f64 / ended as f64)
        } else {
            serde_json::Value::Null
        };
    }
    Ok(status)
}
#[tauri::command]
async fn radio_snapshot(
    s: tauri::State<'_, State>,
) -> Result<spotifolder_core::radio::service::Status> {
    let mut status = radio_snapshot_impl(&s)?;
    if !s.offline {
        if let Err(message) = s.client.scheduler.ensure_available("/search").await {
            status.state = "error".into();
            status.message = Some(message);
        }
    }
    Ok(status)
}
#[tauri::command]
async fn radio_stop(app: tauri::AppHandle, s: tauri::State<'_, State>) -> Result<()> {
    stop_radio(&s, Some(&app));
    let _q = s.queue.lock().await;
    Ok(())
}
#[tauri::command]
fn radio_set_adventurousness(
    value: f64,
    avoid_recent: bool,
    allow_seed_artist: bool,
    prefer_liked: bool,
    match_sound: bool,
    app: tauri::AppHandle,
    s: tauri::State<State>,
) -> Result<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) || (value * 4.).fract().abs() > 0.001 {
        return Err("Choose one of the five radio detents".into());
    }
    s.db.set("radio_adventurousness", &value.to_string())?;
    s.db.set("radio_avoid_recent", &avoid_recent.to_string())?;
    s.db.set("radio_allow_seed_artist", &allow_seed_artist.to_string())?;
    s.db.set("radio_prefer_liked", &prefer_liked.to_string())?;
    s.db.set("radio_match_sound", &match_sound.to_string())?;
    let mut r = s.radio.lock().unwrap();
    r.status.adventurousness = value;
    r.status.avoid_recent = avoid_recent;
    r.status.allow_seed_artist = allow_seed_artist;
    r.status.prefer_liked = prefer_liked;
    r.status.match_sound = match_sound;
    let _ = app.emit("radio_status", &r.status);
    Ok(())
}
#[tauri::command]
async fn radio_steer(
    action: String,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    let mut q = s.queue.lock().await;
    let current = q
        .current
        .clone()
        .filter(|e| e.radio_session_id.is_some())
        .ok_or_else(|| AppError::from("Play a Radio track first"))?;
    let track = current.track;
    let artist = track
        .artists
        .split(", ")
        .next()
        .unwrap_or(&track.artists)
        .to_string();
    {
        let mut r = s.radio.lock().unwrap();
        if r.status.session != current.radio_session_id || r.status.state == "idle" {
            return Err("This Radio station has stopped".into());
        }
        match action.as_str() {
            "more" => r.steer = vec![(artist.clone(), track.name.clone())],
            "ban" => {
                r.banned
                    .insert(spotifolder_core::radio::normalize::normalize(&artist));
                r.banned.insert(format!("id:{}", track.artist_id));
            }
            _ => return Err("Unknown Radio action".into()),
        }
        spotifolder_core::radio::service::save_station(
            &s.db,
            &r,
            spotifolder_core::lastfm::now_ms(),
        )?;
    }
    let mut next = q.clone();
    if action == "more" {
        next.drop_radio_after(2, |_| true);
    } else {
        next.drop_radio_after(0, |t| t.artist_id == track.artist_id);
    }
    persist(&s, &next)?;
    *q = next;
    emit(&app, &q);
    maybe_refill(&app, &s, &q);
    Ok(())
}
#[tauri::command]
async fn radio_available(s: tauri::State<'_, State>) -> Result<()> {
    s.client.scheduler.ensure_available("/search").await?;
    Ok(())
}
#[tauri::command]
async fn radio_start(
    kind: String,
    id: String,
    app: tauri::AppHandle,
    s: tauri::State<'_, State>,
) -> Result<()> {
    if !valid_id(&id) || !["track", "artist"].contains(&kind.as_str()) {
        return Err("Choose a track or artist".into());
    }
    s.client.scheduler.ensure_available("/search").await?;
    if s.device.lock().unwrap().is_none() {
        return Err("Connect the player first".into());
    }
    let _q = s.queue.lock().await;
    stop_radio(&s, None);
    let g = {
        let mut r = s.radio.lock().unwrap();
        r.status.seed = None;
        r.status.session = None;
        r.seen.clear();
        r.recent.clear();
        r.steer.clear();
        r.banned.clear();
        r.retries = 0;
        r.building = true;
        r.status.state = "building".into();
        r.status.metrics = serde_json::json!({});
        let _ = app.emit("radio_status", &r.status);
        r.generation
    };
    let handle = app.clone();
    let job = tauri::async_runtime::spawn(async move {
        run_radio(handle, g, Some((kind, id))).await;
    });
    *s.radio_job.lock().unwrap() = Some(job);
    Ok(())
}
fn maybe_refill(app: &tauri::AppHandle, s: &State, q: &Queue) {
    if s.playback.lock().unwrap()["mode"] != "local" || s.device.lock().unwrap().is_none() {
        return;
    }
    let g = {
        let mut r = s.radio.lock().unwrap();
        let count = q
            .upcoming
            .iter()
            .filter(|e| e.radio_session_id == r.status.session)
            .count();
        r.claim(count)
    };
    if let Some(g) = g {
        let handle = app.clone();
        let job = tauri::async_runtime::spawn(async move {
            run_radio(handle, g, None).await;
        });
        *s.radio_job.lock().unwrap() = Some(job);
    }
}
async fn run_radio(app: tauri::AppHandle, g: u64, start: Option<(String, String)>) {
    let s = app.state::<State>();
    let calls = s
        .client
        .scheduler
        .lane_calls(spotifolder_core::spotify::Priority::Radio);
    let result = build_radio(&app, &s, g, start, calls).await;

    if let Err(error) = result {
        let mut r = s.radio.lock().unwrap();
        if r.accepts(g) {
            r.building = false;
            r.status.state = "error".into();
            r.status.message = Some(error.to_string());
            r.retries += 1;
            r.status.metrics["failed_refill_spotify_calls"] = serde_json::json!(
                s.client
                    .scheduler
                    .lane_calls(spotifolder_core::spotify::Priority::Radio)
                    - calls
            );
            let delay = error
                .message
                .split("retry in ")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(5 * 2u64.pow(u32::from(r.retries)));
            r.retry_at = Some(Instant::now() + std::time::Duration::from_secs(delay));
            let _ = app.emit("radio_status", &r.status);
        }
    }
}
async fn build_radio(
    app: &tauri::AppHandle,
    s: &State,
    g: u64,
    start: Option<(String, String)>,
    calls: usize,
) -> Result<()> {
    if start.is_some() {
        s.client.scheduler.ensure_available("/search").await?;
    }
    let seed = if let Some((kind, id)) = &start {
        tokio::time::timeout(
            std::time::Duration::from_secs(25),
            spotifolder_core::radio::service::seed(&s.client.scheduler, kind, id),
        )
        .await
        .map_err(|_| AppError::from("Radio seed timed out. Your queued music is preserved."))??
    } else {
        s.radio
            .lock()
            .unwrap()
            .status
            .seed
            .clone()
            .ok_or_else(|| AppError::from("Radio has no seed"))?
    };
    let (a, avoid, allow, liked, sound, mut seen, recent, session, steer, banned) = {
        let mut r = s.radio.lock().unwrap();
        if !r.accepts(g) {
            return Ok(());
        }
        r.status.seed = Some(seed.clone());
        if start.is_some() {
            if let Some(t) = &seed.track {
                r.seen.insert(format!("id:{}", t.id));
                r.seen.insert(format!(
                    "{}|{}",
                    t.artist_id,
                    spotifolder_core::radio::normalize::normalize(&t.name)
                ));
                if let Some(isrc) = &t.isrc {
                    r.seen.insert(format!("isrc:{}", isrc.to_uppercase()));
                }
            }
        }
        let st = &r.status;
        (
            st.adventurousness,
            st.avoid_recent,
            st.allow_seed_artist,
            st.prefer_liked,
            st.match_sound,
            r.seen.clone(),
            r.recent.clone(),
            st.session,
            r.steer.clone(),
            r.banned.clone(),
        )
    };
    let mut provider = s.radio_provider.lock().await;
    let opener = if start.is_some() && seed.track.is_none() {
        spotifolder_core::radio::service::artist_opener(&mut provider, &s.client.scheduler, &seed)
            .await
    } else {
        None
    };
    if let Some(t) = &opener {
        seen.extend(spotifolder_core::radio::duplicate_keys(t));
    }
    let mut batch = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        spotifolder_core::radio::service::build(
            &mut provider,
            &s.client.scheduler,
            &s.db,
            spotifolder_core::radio::service::BuildInput {
                seed: &seed,
                adventurousness: a,
                avoid_recent: avoid,
                allow_seed_artist: allow,
                prefer_liked: liked,
                match_sound: sound,
                seen: &seen,
                recent: &recent,
                session,
                steer: &steer,
                banned: &banned,
            },
        ),
    )
    .await
    .map_err(|_| AppError::from("Radio timed out. Your queued music is preserved."))??;
    drop(provider);
    batch.metrics["spotify_calls"] = serde_json::json!(
        s.client
            .scheduler
            .lane_calls(spotifolder_core::spotify::Priority::Radio)
            - calls
    );
    let mut q = s.queue.lock().await;
    if !s.radio.lock().unwrap().accepts(g) {
        return Ok(());
    }
    s.db.tracks(batch.tracks.clone())?;
    let mut next = q.clone();
    let resume = s.player.lock().unwrap().as_ref().and_then(|p| {
        (start.is_some()
            && !p.ended
            && seed.track.is_some()
            && (p.track.id == seed.id || p.linked_from.as_deref() == Some(seed.id.as_str())))
        .then_some(p.paused)
    });
    let position = if resume.is_some() {
        current_position(s)
    } else {
        0
    };
    let seed_track = seed
        .track
        .clone()
        .or_else(|| opener.as_ref().and_then(|t| t.track.clone()));
    let id = if start.is_some() {
        s.db.write(move|c|{c.execute("INSERT INTO radio_session(seed_kind,seed_id,adventurousness,started_at) VALUES(?1,?2,?3,?4)",rusqlite::params![seed.kind,seed.id,a,spotifolder_core::lastfm::now_ms()])?;Ok(c.last_insert_rowid())})?
    } else {
        session.ok_or_else(|| AppError::from("Radio session ended"))?
    };
    if start.is_some() {
        next.start_radio(seed_track, batch.tracks, id);
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            issue(s, &mut next, position, true),
        )
        .await
        .map_err(|_| {
            AppError::from("Radio playback request timed out. Your saved queue is preserved.")
        })??;
        match resume {
            Some(true) => pause(s).await?,
            Some(false) => {}
            None => s.recorder.lock().unwrap().close(&s.db, "skipped")?,
        }
    } else {
        let exhausted = next.current.is_none()
            || next.upcoming.is_empty()
                && s.player.lock().unwrap().as_ref().is_some_and(|p| p.ended);
        let had_current = next.current.is_some();
        next.append_radio(batch.tracks, id);
        if next.current.is_none() && !next.upcoming.is_empty() {
            next.advance();
        }
        if exhausted {
            if had_current {
                next.advance();
            }
            tokio::time::timeout(
                std::time::Duration::from_secs(30),
                issue(s, &mut next, 0, false),
            )
            .await
            .map_err(|_| {
                AppError::from("Radio playback request timed out. Your saved queue is preserved.")
            })??;
        }
    }
    persist(s, &next)?;
    *q = next;
    emit(app, &q);
    let _ = app.emit("playback_mode", s.playback.lock().unwrap().clone());
    let mut r = s.radio.lock().unwrap();
    r.status.session = Some(id);
    r.status.metrics = batch.metrics;
    r.status.state = "ready".into();
    r.status.message = None;
    r.retries = 0;
    r.retry_at = None;
    r.building = false;
    r.steer.clear();
    for t in opener.into_iter().chain(batch.resolved) {
        r.seen.extend(spotifolder_core::radio::duplicate_keys(&t));
        r.recent.push(t);
    }
    let n = r.recent.len();
    if n > 20 {
        r.recent.drain(..n - 20);
    }
    spotifolder_core::radio::service::save_station(&s.db, &r, spotifolder_core::lastfm::now_ms())?;
    let _ = app.emit("radio_status", &r.status);
    Ok(())
}
pub fn run() {
    let started = Instant::now();
    let epoch = spotifolder_core::perf::epoch_ms();
    let offline = std::env::args().any(|a| a == "--offline");
    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::ShortcutState;
                    let code = format!("{:?}", shortcut.key);
                    let pressed = event.state() == ShortcutState::Pressed;
                    if let Some(action) =
                        spotifolder_core::windows_prefs::media_action(&code, pressed)
                    {
                        let _ = app.emit("media_action", action);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(move |app| setup(app, started, epoch, offline))
        .on_window_event(|window, event| {
            let Some(view) = window.app_handle().get_webview_window(window.label()) else {
                return;
            };
            match event {
                tauri::WindowEvent::Resized(_) if view.is_visible().unwrap_or(true) => {
                    low_memory(&view, view.is_minimized().unwrap_or(false))
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let s = view.state::<State>();
                    if *s.close_to_tray.lock().unwrap() {
                        api.prevent_close();
                        let _ = view.hide();
                        low_memory(&view, true);
                    } else if s.mini.lock().unwrap().is_some() {
                        api.prevent_close();
                        let _ = set_mini(&view, &s, false);
                        let _ = view.close();
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            auth_status,
            access_token,
            login,
            cancel_login,
            logout,
            bootstrap,
            device_ready,
            load_tracks,
            queue_action,
            step,
            report_player_state,
            liked,
            like,
            setting,
            history,
            diagnostics,
            mark,
            open_track,
            album_artwork,
            library_snapshot,
            library_sync,
            local_search,
            search,
            collection_cached,
            collection,
            artist,
            play_collection,
            play_cached_tracks,
            play_context,
            focus_player,
            external_queue,
            transfer_here,
            open_resource,
            radio_available,
            radio_start,
            radio_steer,
            radio_set_adventurousness,
            radio_stop,
            radio_snapshot,
            windows_preferences,
            windows_preference,
            mini_player
        ])
        .build(tauri::generate_context!())
        .expect("Spotifolder startup failed");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            let s = app.state::<State>();
            if let Some(job) = s.radio_job.lock().unwrap().take() {
                job.abort();
            }
            let _ = s.recorder.lock().unwrap().close(&s.db, "stopped");
        }
    });
}
fn setup(
    app: &mut tauri::App,
    started: Instant,
    epoch: f64,
    offline: bool,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let db = Db::open(&spotifolder_core::data_dir().join("spotifolder.sqlite"))?;
    let queue = db
        .setting("queue")?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut radio = radio_session(&db)?;
    spotifolder_core::radio::service::resume_station(
        &db,
        &mut radio,
        &queue,
        spotifolder_core::lastfm::now_ms(),
    )?;
    let perf = Perf::new(started, epoch)?;
    perf.mark("db_open", started.elapsed().as_secs_f64() * 1000.0)?;
    let auth = Auth::new();
    let client = Client {
        scheduler: if offline {
            Scheduler::offline(auth.clone())
        } else {
            Scheduler::new(auth.clone())
        },
    };
    app.manage(State {
        offline,
        media_enabled: Mutex::new(false),
        close_to_tray: Mutex::new(false),
        windows_notice: Mutex::new(None),
        undo: Mutex::new(None),
        mini: Mutex::new(None),
        radio: Mutex::new(radio),
        radio_provider: tokio::sync::Mutex::new(spotifolder_core::lastfm::LastFm::production(
            db.clone(),
        )?),
        radio_job: Mutex::new(None),
        library: Library::new(db.clone(), client.clone()),
        playback: Mutex::new(serde_json::json!({"mode":"local"})),
        client,
        auth,
        db: db.clone(),
        queue: tokio::sync::Mutex::new(queue),
        recorder: Mutex::new(Recorder::new()),
        device: Mutex::new(None),
        player: Mutex::new(None),
        position_at: Mutex::new(Instant::now()),
        awaiting: Mutex::new(None),
        perf,
    });
    if !offline && db.setting("media_keys")?.as_deref() == Some("true") {
        if let Err(error) = set_media_keys(app.handle(), true) {
            *app.state::<State>().windows_notice.lock().unwrap() = Some(error.to_string());
        }
    }
    if db.setting("close_to_tray")?.as_deref() == Some("true") {
        if let Err(error) = set_tray(app.handle(), true) {
            *app.state::<State>().windows_notice.lock().unwrap() = Some(error.to_string());
        }
    }
    let mut notices = app.state::<State>().client.scheduler.notices();
    let notice_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        while notices.changed().await.is_ok() {
            let seconds = *notices.borrow_and_update();
            let _ = notice_handle.emit("rate_limited", seconds);
        }
    });
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        if offline {
            return;
        }
        let _ = db.housekeeping();
        let mut saved = String::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let s = handle.state::<State>();
            let _ = s.recorder.lock().unwrap().idle(&s.db);
            let _ = s.db.housekeeping();
            let q = s.queue.lock().await;
            maybe_refill(&handle, &s, &q);
            save_position(&s, &q, &mut saved);
        }
    });
    let window =
        tauri::WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("Spotifolder")
            .inner_size(1200., 800.)
            .min_inner_size(820., 560.)
            .on_navigation(|u| {
                (u.scheme() == "http"
                    && u.host_str() == Some("127.0.0.1")
                    && u.port() == Some(1421))
                    || (u.scheme() == "http" && u.host_str() == Some("tauri.localhost"))
                    || (u.scheme() == "tauri" && u.host_str() == Some("localhost"))
            })
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .devtools(cfg!(debug_assertions))
            .build()?;
    window.with_webview(|view| {
        use windows_core::Interface;
        unsafe {
            let Ok(core) = view.controller().CoreWebView2() else {
                return;
            };
            let Ok(settings) = core.Settings() else {
                return;
            };
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            if !cfg!(debug_assertions) {
                let _ = settings.SetAreDevToolsEnabled(false);
                if let Ok(s) = settings
                    .cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3>(
                ) {
                    let _ = s.SetAreBrowserAcceleratorKeysEnabled(false);
                }
            }
        }
    })?;
    Ok(())
}
fn radio_session(
    db: &Db,
) -> std::result::Result<spotifolder_core::radio::service::Session, String> {
    let enabled = |key: &str| -> std::result::Result<bool, String> {
        Ok(db.setting(key)?.as_deref() != Some("false"))
    };
    Ok(spotifolder_core::radio::service::Session {
        status: spotifolder_core::radio::service::Status {
            adventurousness: db
                .setting("radio_adventurousness")?
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .unwrap_or(0.5),
            avoid_recent: enabled("radio_avoid_recent")?,
            allow_seed_artist: enabled("radio_allow_seed_artist")?,
            prefer_liked: enabled("radio_prefer_liked")?,
            match_sound: enabled("radio_match_sound")?,
            ..Default::default()
        },
        ..Default::default()
    })
}
fn low_memory(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    static LOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if LOW.swap(low, std::sync::atomic::Ordering::Relaxed) == low {
        return;
    }
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let _ = window.with_webview(move |view| {
        use windows_core::Interface;
        unsafe {
            if let Ok(core) = view.controller().CoreWebView2() {
                if let Ok(core) = core.cast::<ICoreWebView2_19>() {
                    let _ = core.SetMemoryUsageTargetLevel(level);
                }
            }
        }
    });
}
