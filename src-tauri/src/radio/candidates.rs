use super::normalize::normalize;
use crate::lastfm::SimilarityProvider;
use rand::{
    distributions::{Distribution, WeightedIndex},
    Rng,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Candidate {
    pub artist: String,
    pub title: String,
    pub similarity: f64,
    pub listeners: f64,
    pub score: f64,
}
fn number(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.)
}
fn tracks(value: &Value, artist: Option<&str>, similarity: f64) -> Vec<Candidate> {
    let rows = value["similartracks"]["track"]
        .as_array()
        .or_else(|| value["toptracks"]["track"].as_array());
    rows.into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(Candidate {
                artist: artist.or_else(|| t["artist"]["name"].as_str())?.into(),
                title: t["name"].as_str()?.into(),
                similarity: if artist.is_some() {
                    similarity * 0.9f64.powi(i as i32)
                } else {
                    number(&t["match"])
                },
                listeners: number(&t["listeners"]),
                score: 0.,
            })
        })
        .collect()
}
pub fn top_tracks_of(value: &Value, artist: &str) -> Vec<Candidate> {
    tracks(value, Some(artist), 0.8)
}
pub async fn generate(
    provider: &mut impl SimilarityProvider,
    artist: &str,
    title: Option<&str>,
    a: f64,
    rng: &mut impl Rng,
) -> Result<Vec<Candidate>, String> {
    let mut pool = if let Some(title) = title {
        match provider.similar_tracks(artist, title).await {
            Ok(value) => tracks(&value, None, 1.),
            Err(error) if error == "Last.fm API error 6" => vec![],
            Err(error) => return Err(error),
        }
    } else {
        vec![]
    };
    pool.retain(|t| t.similarity >= 0.3 - 0.25 * a);
    let similar = provider.similar_artists(artist).await?;
    let mut artists: Vec<(String, f64)> = similar["similarartists"]["artist"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some((t["name"].as_str()?.into(), number(&t["match"]))))
        .collect();
    artists.sort_by(|a, b| b.1.total_cmp(&a.1));
    artists.truncate((10. + 30. * a) as usize);
    let mut sampled = vec![];
    for _ in 0..((6. + 6. * a) as usize).min(artists.len()) {
        let weights: Vec<_> = artists.iter().map(|x| x.1.max(0.001)).collect();
        let index = WeightedIndex::new(weights)
            .map_err(|_| "Invalid similarity weights")?
            .sample(rng);
        sampled.push(artists.remove(index));
    }
    if a > 0.6 {
        let excluded: std::collections::HashSet<_> = similar["similarartists"]["artist"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["name"].as_str().map(normalize))
            .collect();
        let mut extra = vec![];
        for (name, m1) in sampled.iter().take(2) {
            let second = provider.similar_artists(name).await?;
            if let Some(rows) = second["similarartists"]["artist"].as_array() {
                for item in rows.iter().take(4) {
                    if let Some(name) = item["name"].as_str() {
                        if !excluded.contains(&normalize(name))
                            && normalize(name) != normalize(artist)
                        {
                            extra.push((name.into(), m1 * number(&item["match"])));
                        }
                    }
                }
            }
        }
        sampled.extend(extra);
    }
    let mut seen = std::collections::HashSet::new();
    for (name, similarity) in sampled {
        if seen.insert(normalize(&name)) {
            pool.extend(tracks(
                &provider.top_tracks(&name).await?,
                Some(&name),
                similarity,
            ));
        }
    }
    pool.extend(tracks(
        &provider.top_tracks(artist).await?,
        Some(artist),
        0.8,
    ));
    // Familiar signals are deliberately empty for Phase 0; library and history arrive in Phase 1.
    let mut by_song = std::collections::HashMap::<String, Candidate>::new();
    for candidate in pool {
        let key = format!(
            "{}|{}",
            normalize(&candidate.artist),
            normalize(&candidate.title)
        );
        by_song
            .entry(key)
            .and_modify(|prior| {
                if candidate.similarity > prior.similarity {
                    let listeners = prior.listeners.max(candidate.listeners);
                    *prior = candidate.clone();
                    prior.listeners = listeners;
                } else {
                    prior.listeners = prior.listeners.max(candidate.listeners);
                }
            })
            .or_insert(candidate);
    }
    let mut pool: Vec<_> = by_song.into_values().collect();
    pool.sort_by(|a, b| a.artist.cmp(&b.artist).then(a.title.cmp(&b.title)));
    if pool.len() < 10 {
        return Err("Not enough Last.fm data for this seed".into());
    }
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use serde_json::json;
    struct UnknownTrack {
        error: String,
    }
    impl SimilarityProvider for UnknownTrack {
        async fn similar_tracks(&mut self, _: &str, _: &str) -> Result<Value, String> {
            Err(self.error.clone())
        }
        async fn similar_artists(&mut self, _: &str) -> Result<Value, String> {
            Ok(json!({"similarartists":{"artist":[{"name":"Other","match":"0.9"}]}}))
        }
        async fn top_tracks(&mut self, _: &str) -> Result<Value, String> {
            Ok(
                json!({"toptracks":{"track":(0..20).map(|i|json!({"name":format!("Song{i}"),"listeners":1000})).collect::<Vec<_>>()}}),
            )
        }
    }
    #[tokio::test]
    async fn unknown_track_uses_artist_fallback_but_network_errors_survive() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let pool = generate(
            &mut UnknownTrack {
                error: "Last.fm API error 6".into(),
            },
            "Seed",
            Some("Unknown"),
            0.5,
            &mut rng,
        )
        .await
        .unwrap();
        assert!(pool.len() >= 10);
        let error = generate(
            &mut UnknownTrack {
                error: "Cannot reach Last.fm".into(),
            },
            "Seed",
            Some("Unknown"),
            0.5,
            &mut rng,
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Cannot reach Last.fm");
    }
}
