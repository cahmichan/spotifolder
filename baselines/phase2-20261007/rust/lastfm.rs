use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub struct LastFm {
    http: reqwest::Client,
    db: Connection,
    last: Instant,
    pub network_calls: usize,
    pub cache_hits: usize,
}
// Internal provider contract: the Phase 0 SQLite connection is deliberately single-threaded.
#[allow(async_fn_in_trait)]
pub trait SimilarityProvider {
    async fn similar_tracks(&mut self, artist: &str, title: &str) -> Result<Value, String>;
    async fn similar_artists(&mut self, artist: &str) -> Result<Value, String>;
    async fn top_tracks(&mut self, artist: &str) -> Result<Value, String>;
}
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
impl LastFm {
    pub fn new() -> Result<Self, String> {
        let folder = crate::data_dir();
        std::fs::create_dir_all(&folder).map_err(|_| "Cannot create cache folder")?;
        let db = Connection::open(folder.join("phase0-radio.sqlite"))
            .map_err(|_| "Cannot open radio cache")?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS similarity_cache(provider TEXT,kind TEXT,key TEXT,payload TEXT,fetched_at INTEGER,PRIMARY KEY(provider,kind,key)); CREATE TABLE IF NOT EXISTS resolution(key TEXT PRIMARY KEY,spotify_id TEXT,confidence REAL,resolved_at INTEGER,payload TEXT);").map_err(|_|"Cannot initialize radio cache")?;
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| "HTTP initialization failed")?,
            db,
            last: Instant::now() - Duration::from_secs(1),
            network_calls: 0,
            cache_hits: 0,
        })
    }
    pub fn resolution(&self, key: &str) -> Option<Value> {
        self.db.query_row("SELECT payload FROM resolution WHERE key=?1 AND (spotify_id IS NOT NULL OR resolved_at>?2)",params![key,now_ms()-30*86400000],|r|r.get::<_,String>(0)).ok().and_then(|s|serde_json::from_str(&s).ok())
    }
    pub fn save_resolution(&self, key: &str, payload: &Value) -> Result<(), String> {
        self.db
            .execute(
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
        let cached=self.db.query_row("SELECT payload FROM similarity_cache WHERE provider='lastfm' AND kind=?1 AND key=?2 AND fetched_at>?3",params![method,key,now_ms()-30*86400000],|r|r.get::<_,String>(0)).ok();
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
        self.db
            .execute(
                "INSERT OR REPLACE INTO similarity_cache VALUES('lastfm',?1,?2,?3,?4)",
                params![method, key, value.to_string(), now_ms()],
            )
            .map_err(|_| "Cannot save Last.fm cache")?;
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
}
