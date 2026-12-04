use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub struct LastFm {
    http: reqwest::Client,
    db: Cache,
    last: Instant,
    pub network_calls: usize,
    pub cache_hits: usize,
    pub resolution_hits: std::sync::atomic::AtomicUsize,
    pub resolution_reads: std::sync::atomic::AtomicUsize,
}
enum Cache {
    Prototype(Connection),
    Production(crate::db::Db),
}
// Internal provider contract: the Phase 0 SQLite connection is deliberately single-threaded.
#[allow(async_fn_in_trait)]
pub trait SimilarityProvider {
    async fn similar_tracks(&mut self, artist: &str, title: &str) -> Result<Value, String>;
    async fn similar_artists(&mut self, artist: &str) -> Result<Value, String>;
    async fn top_tracks(&mut self, artist: &str) -> Result<Value, String>;
    async fn artist_tags(&mut self, _artist: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }
    async fn track_tags(&mut self, _artist: &str, _title: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }
}
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
impl LastFm {
    pub fn new() -> Result<Self, String> {
        Self::at(&crate::data_dir().join("phase0-radio.sqlite"))
    }
    pub fn at(path: &std::path::Path) -> Result<Self, String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|_| "Cannot create cache folder")?;
        }
        let db = Connection::open(path).map_err(|_| "Cannot open radio cache")?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS similarity_cache(provider TEXT,kind TEXT,key TEXT,payload TEXT,fetched_at INTEGER,PRIMARY KEY(provider,kind,key)); CREATE TABLE IF NOT EXISTS resolution(key TEXT PRIMARY KEY,spotify_id TEXT,confidence REAL,resolved_at INTEGER,payload TEXT);").map_err(|_|"Cannot initialize radio cache")?;
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| "HTTP initialization failed")?,
            db: Cache::Prototype(db),
            last: Instant::now() - Duration::from_secs(1),
            network_calls: 0,
            cache_hits: 0,
            resolution_hits: std::sync::atomic::AtomicUsize::new(0),
            resolution_reads: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    pub fn production(db: crate::db::Db) -> Result<Self, String> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| "HTTP initialization failed")?,
            db: Cache::Production(db),
            last: Instant::now() - Duration::from_secs(1),
            network_calls: 0,
            cache_hits: 0,
            resolution_hits: std::sync::atomic::AtomicUsize::new(0),
            resolution_reads: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    fn cached(&self, kind: &str, key: &str) -> Option<String> {
        let since = now_ms() - 30 * 86400000;
        match &self.db {
            Cache::Prototype(c) => c.query_row("SELECT payload FROM similarity_cache WHERE provider='lastfm' AND kind=?1 AND key=?2 AND fetched_at>?3",params![kind,key,since],|r|r.get(0)).ok(),
            Cache::Production(db) => db.read(|c| { use rusqlite::OptionalExtension; c.query_row("SELECT payload FROM similarity_cache WHERE provider='lastfm' AND kind=?1 AND key=?2 AND fetched_at>?3",params![kind,key,since],|r|r.get(0)).optional() }).ok().flatten()
        }
    }
    fn save(&self, kind: &str, key: &str, value: &Value) -> Result<(), String> {
        let kind = kind.to_string();
        let key = key.to_string();
        let payload = value.to_string();
        match &self.db {
            Cache::Prototype(c) => c
                .execute(
                    "INSERT OR REPLACE INTO similarity_cache VALUES('lastfm',?1,?2,?3,?4)",
                    params![kind, key, payload, now_ms()],
                )
                .map(|_| ())
                .map_err(|_| "Cannot save Last.fm cache".into()),
            Cache::Production(db) => db.write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO similarity_cache VALUES('lastfm',?1,?2,?3,?4)",
                    params![kind, key, payload, now_ms()],
                )?;
                Ok(())
            }),
        }
    }
    pub fn resolution(&self, key: &str) -> Option<Value> {
        use std::sync::atomic::Ordering;
        self.resolution_reads.fetch_add(1, Ordering::Relaxed);
        let value = match &self.db {
            Cache::Prototype(c) => c
                .query_row(
                    "SELECT payload FROM resolution WHERE key=?1 AND resolved_at>?2",
                    params![key, now_ms() - 30 * 86400000],
                    |r| r.get::<_, String>(0),
                )
                .ok(),
            Cache::Production(_) => self.cached("resolution-v1", key),
        }
        .and_then(|s| serde_json::from_str(&s).ok());
        if value.is_some() {
            self.resolution_hits.fetch_add(1, Ordering::Relaxed);
        }
        value
    }
    pub fn save_resolution(&self, key: &str, payload: &Value) -> Result<(), String> {
        if let Cache::Production(db) = &self.db {
            self.save("resolution-v1", key, payload)?;
            let key = key.to_string();
            let id = payload["id"].as_str().map(str::to_string);
            let confidence = payload["confidence"].as_f64().unwrap_or(0.);
            return db.write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO resolution VALUES(?1,?2,?3,?4)",
                    params![key, id, confidence, now_ms()],
                )?;
                Ok(())
            });
        }
        let Cache::Prototype(db) = &self.db else {
            unreachable!()
        };
        db.execute(
            "INSERT OR REPLACE INTO resolution VALUES(?1,?2,?3,?4,?5)",
            params![
                key,
                payload["id"].as_str(),
                payload["confidence"].as_f64().unwrap_or(0.),
                now_ms(),
                payload.to_string()
            ],
        )
        .map_err(|_| "Cannot save resolution cache")?;
        Ok(())
    }
    async fn call(
        &mut self,
        method: &str,
        artist: &str,
        track: Option<&str>,
        limit: &str,
    ) -> Result<Value, String> {
        let key = json!([artist.to_lowercase(), track.map(str::to_lowercase)]).to_string();
        let cached = self.cached(method, &key);
        if let Some(value) = cached.and_then(|s| serde_json::from_str(&s).ok()) {
            self.cache_hits += 1;
            return Ok(value);
        }
        let wait = Duration::from_millis(250).saturating_sub(self.last.elapsed());
        tokio::time::sleep(wait).await;
        let mut query = vec![
            ("method", method),
            ("api_key", env!("LASTFM_API_KEY")),
            ("format", "json"),
            ("artist", artist),
            ("autocorrect", "1"),
            ("limit", limit),
        ];
        if let Some(track) = track {
            query.push(("track", track));
        }
        self.last = Instant::now();
        self.network_calls += 1;
        let response = self
            .http
            .get("https://ws.audioscrobbler.com/2.0/")
            .query(&query)
            .send()
            .await
            .map_err(|_| "Cannot reach Last.fm")?;
        if !response.status().is_success() {
            return Err(format!("Last.fm HTTP {}", response.status().as_u16()));
        }
        let value: Value = response.json().await.map_err(|_| "Invalid Last.fm JSON")?;
        if let Some(code) = value["error"].as_i64() {
            return Err(format!("Last.fm API error {code}"));
        }
        self.save(method, &key, &value)?;
        Ok(value)
    }
}
impl SimilarityProvider for LastFm {
    async fn similar_tracks(&mut self, a: &str, t: &str) -> Result<Value, String> {
        self.call("track.getSimilar", a, Some(t), "100").await
    }
    async fn similar_artists(&mut self, a: &str) -> Result<Value, String> {
        self.call("artist.getSimilar", a, None, "50").await
    }
    async fn top_tracks(&mut self, a: &str) -> Result<Value, String> {
        self.call("artist.getTopTracks", a, None, "20").await
    }
    async fn artist_tags(&mut self, a: &str) -> Result<Value, String> {
        self.call("artist.getTopTags", a, None, "25").await
    }
    async fn track_tags(&mut self, a: &str, t: &str) -> Result<Value, String> {
        self.call("track.getTopTags", a, Some(t), "25").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn production_cache_writes_ledger_and_expires_both_match_types() {
        let db = crate::db::Db::open(&std::env::temp_dir().join(format!(
            "spotifolder-radio-cache-{}.sqlite",
            rand::random::<u64>()
        )))
        .unwrap();
        let provider = LastFm::production(db.clone()).unwrap();
        provider
            .save_resolution("exact", &json!({"id":"spotifyid","confidence":1.}))
            .unwrap();
        provider.save_resolution("missing", &Value::Null).unwrap();
        assert_eq!(provider.resolution("exact").unwrap()["id"], "spotifyid");
        assert!(provider.resolution("missing").unwrap().is_null());
        let count = db
            .read(|c| {
                c.query_row("SELECT COUNT(*) FROM resolution", [], |r| {
                    r.get::<_, i64>(0)
                })
            })
            .unwrap();
        assert_eq!(count, 2);
        db.write(|c| {
            c.execute(
                "UPDATE similarity_cache SET fetched_at=?",
                [now_ms() - 31 * 86400000],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(provider.resolution("exact").is_none());
        assert!(provider.resolution("missing").is_none());
        assert_eq!(provider.network_calls, 0);
    }
}
