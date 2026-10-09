use super::{
    normalize::{normalize, variant_matches},
    Candidate,
};
use crate::{
    lastfm::LastFm,
    spotify::{Method, Priority, Scheduler},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Resolved {
    #[serde(default)]
    pub track: Option<crate::queue::Track>,
    pub id: String,
    pub uri: String,
    pub artist_id: String,
    pub artist: String,
    pub title: String,
    pub album_id: String,
    pub isrc: Option<String>,
    pub confidence: f64,
    pub score: f64,
}
fn safe_search(value: &str) -> String {
    value.replace(['"', '\\'], " ")
}
pub async fn resolve(
    provider: &mut LastFm,
    spotify: &Scheduler,
    c: &Candidate,
) -> Result<Option<Resolved>, String> {
    resolve_with_artist(provider, spotify, c, None).await
}
pub async fn resolve_with_artist(
    provider: &mut LastFm,
    spotify: &Scheduler,
    c: &Candidate,
    expected: Option<&str>,
) -> Result<Option<Resolved>, String> {
    let key = format!(
        "t|{}|{}|{}",
        normalize(&c.artist),
        normalize(&c.title),
        expected.unwrap_or("unbound")
    );
    if let Some(cached) = provider.resolution(&key) {
        if cached.is_null() {
            return Ok(None);
        }
        let mut track: Resolved =
            serde_json::from_value(cached).map_err(|_| "Invalid cached resolution")?;
        track.score = c.score;
        if let Some(metadata) = &track.track {
            track.artist_id = metadata.artist_id.clone();
        }
        return Ok(Some(track));
    }
    let artist_key = format!(
        "a|{}|{}",
        normalize(&c.artist),
        expected.unwrap_or("unbound")
    );
    let artist = if let Some(cached) = provider.resolution(&artist_key) {
        cached
    } else {
        let value = spotify
            .request(
                Priority::Radio,
                Method::GET,
                "/search",
                vec![
                    ("type".into(), "artist".into()),
                    ("q".into(), format!("artist:\"{}\"", safe_search(&c.artist))),
                    ("limit".into(), "5".into()),
                ],
                None,
            )
            .await?;
        let found = artist_identity(&value, &c.artist, expected);
        provider.save_resolution(&artist_key, &found)?;
        found
    };
    let Some(artist_id) = artist["id"].as_str() else {
        provider.save_resolution(&key, &Value::Null)?;
        return Ok(None);
    };
    let result = spotify
        .request(
            Priority::Radio,
            Method::GET,
            "/search",
            vec![
                ("type".into(), "track".into()),
                (
                    "q".into(),
                    format!(
                        "track:\"{}\" artist:\"{}\"",
                        safe_search(&c.title),
                        safe_search(&c.artist)
                    ),
                ),
                ("limit".into(), "5".into()),
            ],
            None,
        )
        .await?;
    let mut matches: Vec<_> = result["tracks"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| {
            accept(c, artist_id, t) && crate::spotify::client::track(t, &t["album"]).is_ok()
        })
        .collect();
    matches.sort_by_key(|t| t["album"]["album_type"].as_str() == Some("compilation"));
    let found = matches.first().and_then(|t| {
        Some(Resolved {
            track: crate::spotify::client::track(t, &t["album"]).ok(),
            id: t["id"].as_str()?.into(),
            uri: t["uri"].as_str()?.into(),
            artist_id: t["artists"][0]["id"].as_str().unwrap_or(artist_id).into(),
            artist: c.artist.clone(),
            title: t["name"].as_str()?.into(),
            album_id: t["album"]["id"].as_str().unwrap_or("").into(),
            isrc: t["external_ids"]["isrc"].as_str().map(str::to_string),
            confidence: artist["confidence"].as_f64().unwrap_or(0.),
            score: c.score,
        })
    });
    provider.save_resolution(
        &key,
        &serde_json::to_value(&found).map_err(|_| "Cannot serialize resolution")?,
    )?;
    Ok(found)
}
fn artist_identity(value: &Value, name: &str, expected: Option<&str>) -> Value {
    let matches: Vec<_> = value["artists"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| {
            a["name"]
                .as_str()
                .is_some_and(|n| normalize(n) == normalize(name))
        })
        .collect();
    let selected = if let Some(id) = expected {
        matches.iter().find(|a| a["id"].as_str() == Some(id))
    } else {
        matches.first()
    };
    selected
        .map(|a| json!({"id":a["id"],"confidence":if matches.len()>1{0.7}else{1.0}}))
        .unwrap_or(Value::Null)
}
pub fn accept(c: &Candidate, artist_id: &str, t: &Value) -> bool {
    t["artists"]
        .as_array()
        .is_some_and(|artists| artists.iter().any(|a| a["id"].as_str() == Some(artist_id)))
        && t["name"].as_str().is_some_and(|name| {
            normalize(name) == normalize(&c.title) && variant_matches(&c.title, name)
        })
        && t["is_playable"].as_bool() != Some(false)
        && t["is_local"].as_bool() != Some(true)
        && t["type"].as_str().is_none_or(|k| k == "track")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bound_identity_keeps_ambiguity_and_rejects_unrelated_id() {
        let rows = json!({"artists":{"items":[{"id":"wrong","name":"The Marias"},{"id":"right","name":"The Marías"}]}});
        let selected = artist_identity(&rows, "The Marías", Some("right"));
        assert_eq!(selected["id"], "right");
        assert_eq!(selected["confidence"], 0.7);
        assert!(artist_identity(&rows, "The Marías", Some("other")).is_null());
    }
    #[test]
    fn homonyms_and_live_rejected() {
        let c = Candidate {
            artist: "Artist".into(),
            title: "Song".into(),
            similarity: 1.,
            listeners: 0.,
            score: 1.,
        };
        assert!(!accept(
            &c,
            "right",
            &json!({"artists":[{"id":"wrong"}],"name":"Song"})
        ));
        assert!(!accept(
            &c,
            "right",
            &json!({"artists":[{"id":"right"}],"name":"Song - Live"})
        ));
        assert!(accept(
            &c,
            "right",
            &json!({"artists":[{"id":"right"}],"name":"Song - 2020 Remaster"})
        ));
        assert!(!accept(
            &c,
            "right",
            &json!({"artists":[{"id":"right"}],"name":"Song","is_playable":false})
        ));
    }
}
