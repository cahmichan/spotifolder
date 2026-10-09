use super::{Method, Priority, Scheduler};
use crate::queue::{valid_id, Track};
use serde_json::Value;
#[derive(Clone)]
pub struct Client {
    pub scheduler: Scheduler,
}
fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}
fn optional(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::to_string)
}
pub fn track(v: &Value, album: &Value) -> Result<Track, String> {
    if v["is_local"].as_bool() == Some(true)
        || v["is_playable"].as_bool() == Some(false)
        || v["type"].as_str().is_some_and(|kind| kind != "track")
    {
        return Err("Spotify returned an unavailable track".into());
    }
    let id = text(v, "id");
    if !valid_id(&id) {
        return Err("Spotify returned an unavailable track".into());
    }
    Ok(Track {
        id,
        name: text(v, "name"),
        artists: v["artists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|a| a["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        artist_id: text(&v["artists"][0], "id"),
        album_id: optional(album, "id"),
        album: optional(album, "name"),
        image: album["images"]
            .as_array()
            .and_then(|a| a.last())
            .and_then(|i| i["url"].as_str())
            .map(str::to_string),
        duration_ms: v["duration_ms"].as_u64().unwrap_or(0),
        isrc: optional(&v["external_ids"], "isrc"),
    })
}
impl Client {
    pub async fn track(&self, id: &str) -> Result<Track, String> {
        if !valid_id(id) {
            return Err("Invalid Spotify track ID".into());
        }
        let v = self
            .scheduler
            .request(
                Priority::Interactive,
                Method::GET,
                &format!("/tracks/{id}"),
                vec![],
                None,
            )
            .await?;
        track(&v, &v["album"])
    }
    pub async fn album(&self, id: &str) -> Result<Vec<Track>, String> {
        if !valid_id(id) {
            return Err("Invalid album ID".into());
        }
        let album = self
            .scheduler
            .request(
                Priority::Interactive,
                Method::GET,
                &format!("/albums/{id}"),
                vec![],
                None,
            )
            .await?;
        let mut page = album["tracks"].clone();
        let mut tracks = Vec::new();
        loop {
            if let Some(items) = page["items"].as_array() {
                for item in items {
                    if let Ok(t) = track(item, &album) {
                        tracks.push(t);
                    }
                }
            }
            if page["next"].is_null() {
                break;
            }
            let offset =
                page["offset"].as_u64().unwrap_or(0) + page["limit"].as_u64().unwrap_or(50);
            if offset > 5000 {
                return Err("Album is too large".into());
            }
            page = self
                .scheduler
                .request(
                    Priority::Interactive,
                    Method::GET,
                    &format!("/albums/{id}/tracks"),
                    vec![
                        ("limit".into(), "50".into()),
                        ("offset".into(), offset.to_string()),
                    ],
                    None,
                )
                .await?;
        }
        if tracks.is_empty() {
            return Err("This album has no playable tracks".into());
        }
        Ok(tracks)
    }
    pub async fn issue(
        &self,
        device: &str,
        uris: Vec<String>,
        position: u64,
        transfer: bool,
        repeat: &str,
    ) -> Result<(), String> {
        if device.is_empty() || device.len() > 128 || uris.is_empty() {
            return Err("Player is not ready".into());
        }
        let query = vec![("device_id".into(), device.to_string())];
        if transfer {
            self.scheduler
                .request(
                    Priority::Interactive,
                    Method::PUT,
                    "/me/player",
                    vec![],
                    Some(serde_json::json!({"device_ids":[device],"play":false})),
                )
                .await?;
            self.scheduler
                .request(
                    Priority::Interactive,
                    Method::PUT,
                    "/me/player/shuffle",
                    vec![
                        ("device_id".into(), device.into()),
                        ("state".into(), "false".into()),
                    ],
                    None,
                )
                .await?;
        }
        self.scheduler
            .request(
                Priority::Playback,
                Method::PUT,
                "/me/player/repeat",
                vec![
                    ("device_id".into(), device.into()),
                    ("state".into(), repeat.into()),
                ],
                None,
            )
            .await?;
        self.scheduler
            .request(
                Priority::Interactive,
                Method::PUT,
                "/me/player/play",
                query,
                Some(
                    serde_json::json!({"uris":uris,"offset":{"position":0},"position_ms":position}),
                ),
            )
            .await?;
        Ok(())
    }
    pub async fn like(&self, id: &str, liked: bool) -> Result<(), String> {
        if !valid_id(id) {
            return Err("Invalid track ID".into());
        }
        self.scheduler
            .request(
                Priority::Interactive,
                if liked { Method::PUT } else { Method::DELETE },
                "/me/library",
                vec![("uris".into(), format!("spotify:track:{id}"))],
                None,
            )
            .await?;
        Ok(())
    }
    pub async fn liked(&self, id: &str) -> Result<bool, String> {
        if !valid_id(id) {
            return Err("Invalid track ID".into());
        }
        let value = self
            .scheduler
            .request(
                Priority::Playback,
                Method::GET,
                "/me/library/contains",
                vec![("uris".into(), format!("spotify:track:{id}"))],
                None,
            )
            .await?;
        value[0]
            .as_bool()
            .ok_or_else(|| "Invalid saved-track response".into())
    }
}
