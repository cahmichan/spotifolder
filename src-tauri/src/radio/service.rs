use super::{
    duplicate_keys, generate, normalize::normalize, resolve_with_artist, station_with_context,
    top_tracks_of, Candidate, Resolved,
};
use crate::{
    db::Db,
    lastfm::{LastFm, SimilarityProvider},
    queue::{Queue, Track},
    spotify::{Method, Priority, Scheduler},
};
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Seed {
    pub kind: String,
    pub id: String,
    pub artist: String,
    pub title: Option<String>,
    pub artist_id: String,
    #[serde(default)]
    pub track: Option<Track>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub state: String,
    pub session: Option<i64>,
    pub seed: Option<Seed>,
    pub adventurousness: f64,
    pub avoid_recent: bool,
    pub allow_seed_artist: bool,
    pub prefer_liked: bool,
    pub match_sound: bool,
    pub message: Option<String>,
    pub metrics: serde_json::Value,
    pub restored: bool,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            state: "idle".into(),
            session: None,
            seed: None,
            adventurousness: 0.5,
            avoid_recent: true,
            allow_seed_artist: true,
            prefer_liked: true,
            match_sound: true,
            message: None,
            metrics: serde_json::json!({}),
            restored: false,
        }
    }
}
#[derive(Default)]
pub struct Session {
    pub generation: u64,
    pub status: Status,
    pub seen: HashSet<String>,
    pub recent: Vec<Resolved>,
    pub building: bool,
    pub retries: u8,
    pub retry_at: Option<std::time::Instant>,
    pub steer: Vec<(String, String)>,
    pub banned: HashSet<String>,
}
impl Session {
    pub fn stop(&mut self) {
        self.generation += 1;
        self.building = false;
        self.status.state = "idle".into();
        self.retry_at = None;
        self.status.message = None;
        self.status.restored = false;
    }
    pub fn claim(&mut self, upcoming: usize) -> Option<u64> {
        if self.status.state == "idle"
            || self.status.session.is_none()
            || self.building
            || upcoming >= 5
            || self.retries >= 3
            || self.retry_at.is_some_and(|t| t > std::time::Instant::now())
        {
            return None;
        }
        self.building = true;
        self.status.state = "building".into();
        Some(self.generation)
    }
    pub fn accepts(&self, generation: u64) -> bool {
        self.generation == generation && self.building
    }
}
pub const STATION_KEY: &str = "radio_station";
const STATION_MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Station {
    pub seed: Seed,
    pub session: i64,
    #[serde(default)]
    pub steer: Vec<(String, String)>,
    #[serde(default)]
    pub banned: Vec<String>,
    pub saved_at: i64,
}
impl Session {
    pub fn station(&self, now: i64) -> Option<Station> {
        let mut banned: Vec<_> = self.banned.iter().cloned().collect();
        banned.sort();
        Some(Station {
            seed: self.status.seed.clone()?,
            session: self.status.session?,
            steer: self.steer.clone(),
            banned,
            saved_at: now,
        })
    }
    pub fn restore(&mut self, station: Station, played: &[Track]) {
        self.seen.clear();
        self.recent.clear();
        for t in station.seed.track.iter().chain(played) {
            if self.seen.contains(&format!("id:{}", t.id)) {
                continue;
            }
            let r = Resolved {
                track: Some(t.clone()),
                id: t.id.clone(),
                uri: t.uri(),
                artist_id: t.artist_id.clone(),
                artist: t.artists.split(", ").next().unwrap_or_default().into(),
                title: t.name.clone(),
                album_id: t.album_id.clone().unwrap_or_default(),
                isrc: t.isrc.clone(),
                confidence: 1.,
                score: 0.,
            };
            self.seen.extend(duplicate_keys(&r));
            self.recent.push(r);
        }
        let n = self.recent.len();
        self.recent.drain(..n.saturating_sub(20));
        self.steer = station.steer;
        self.banned = station.banned.into_iter().collect();
        self.status.seed = Some(station.seed);
        self.status.session = Some(station.session);
        self.status.state = "ready".into();
        self.status.restored = true;
    }
}
pub fn save_station(db: &Db, session: &Session, now: i64) -> Result<(), String> {
    match session.station(now) {
        Some(station) => db.set(
            STATION_KEY,
            &serde_json::to_string(&station).map_err(|_| "Cannot save Radio station")?,
        ),
        None => db.unset(STATION_KEY),
    }
}
pub fn resume_station(
    db: &Db,
    session: &mut Session,
    queue: &Queue,
    now: i64,
) -> Result<bool, String> {
    let Some(station) = db
        .setting(STATION_KEY)?
        .and_then(|v| serde_json::from_str::<Station>(&v).ok())
    else {
        return Ok(false);
    };
    let id = Some(station.session);
    let queued = queue
        .current
        .iter()
        .chain(&queue.upcoming)
        .any(|e| e.radio_session_id == id);
    if !queued || !(0..=STATION_MAX_AGE_MS).contains(&(now - station.saved_at)) {
        db.unset(STATION_KEY)?;
        return Ok(false);
    }
    let mut played: Vec<Track> = db.read(|c| {
        let mut st = c.prepare("SELECT t.id,t.name,t.artists_display,t.primary_artist_id,t.album_id,t.album_name,t.image_url,t.duration_ms,t.isrc FROM play_event e JOIN track t ON t.id=e.track_id WHERE e.radio_session_id=? ORDER BY e.id")?;
        let rows = st.query_map([station.session], |r| {
            Ok(Track {
                id: r.get(0)?,
                name: r.get(1)?,
                artists: r.get(2)?,
                artist_id: r.get(3)?,
                album_id: r.get(4)?,
                album: r.get(5)?,
                image: r.get(6)?,
                duration_ms: r.get::<_, Option<i64>>(7)?.unwrap_or(0) as u64,
                isrc: r.get(8)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()
    })?;
    played.extend(
        queue
            .history
            .iter()
            .chain(&queue.current)
            .chain(&queue.upcoming)
            .filter(|e| e.radio_session_id == id)
            .map(|e| e.track.clone()),
    );
    session.restore(station, &played);
    Ok(true)
}
pub async fn seed(api: &Scheduler, kind: &str, id: &str) -> Result<Seed, String> {
    if !crate::queue::valid_id(id) || !["track", "artist"].contains(&kind) {
        return Err("Choose a Spotify track or artist".into());
    }
    let v = api
        .request(
            Priority::Radio,
            Method::GET,
            &format!("/{}s/{id}", kind),
            vec![],
            None,
        )
        .await?;
    let a = if kind == "track" {
        &v["artists"][0]
    } else {
        &v
    };
    Ok(Seed {
        track: if kind == "track" {
            Some(crate::spotify::client::track(&v, &v["album"])?)
        } else {
            None
        },
        kind: kind.into(),
        id: id.into(),
        artist: a["name"].as_str().ok_or("Artist unavailable")?.into(),
        title: if kind == "track" {
            Some(v["name"].as_str().ok_or("Track unavailable")?.into())
        } else {
            None
        },
        artist_id: a["id"].as_str().ok_or("Artist unavailable")?.into(),
    })
}
pub fn completed_seeds(db: &Db, session: Option<i64>) -> Result<Vec<(String, String)>, String> {
    if let Some(id) = session {
        db.read(|c|{let mut st=c.prepare("SELECT COALESCE(a.name,t.artists_display),t.name FROM play_event e JOIN track t ON t.id=e.track_id LEFT JOIN artist a ON a.id=t.primary_artist_id WHERE radio_session_id=? AND end_reason='completed' AND NOT EXISTS(SELECT 1 FROM play_event later WHERE later.radio_session_id=e.radio_session_id AND later.track_id=e.track_id AND later.id>e.id AND later.end_reason='skipped' AND later.played_ms<30000) ORDER BY EXISTS(SELECT 1 FROM library_item l WHERE l.kind='track' AND l.id=e.track_id) DESC,e.id DESC LIMIT 3")?;let rows=st.query_map([id],|r|Ok((r.get(0)?,r.get(1)?)))?;rows.collect::<rusqlite::Result<_>>()})
    } else {
        Ok(vec![])
    }
}
pub fn session_skips(db: &Db, session: Option<i64>) -> Result<HashMap<String, u32>, String> {
    let Some(id) = session else {
        return Ok(HashMap::new());
    };
    let rows: Vec<(String, u32)> = db.read(|c| {
        let mut st = c.prepare("SELECT COALESCE(a.name,t.artists_display),COUNT(*) FROM play_event e JOIN track t ON t.id=e.track_id LEFT JOIN artist a ON a.id=t.primary_artist_id WHERE e.radio_session_id=? AND e.end_reason='skipped' AND e.played_ms<30000 GROUP BY 1")?;
        let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()
    })?;
    let mut skips = HashMap::new();
    for (artist, n) in rows {
        let primary = artist.split(", ").next().unwrap_or(&artist).to_string();
        *skips.entry(normalize(&primary)).or_default() += n;
    }
    Ok(skips)
}
pub fn banned(set: &HashSet<String>, artist: &str, artist_id: Option<&str>) -> bool {
    set.contains(&normalize(artist))
        || artist_id.is_some_and(|id| set.contains(&format!("id:{id}")))
}
pub async fn artist_opener(
    provider: &mut LastFm,
    api: &Scheduler,
    seed: &Seed,
) -> Option<Resolved> {
    let top = provider.top_tracks(&seed.artist).await.ok()?;
    for c in top_tracks_of(&top, &seed.artist).into_iter().take(3) {
        if let Ok(Some(t)) = resolve_with_artist(provider, api, &c, Some(&seed.artist_id)).await {
            if t.track.is_some() {
                return Some(t);
            }
        }
    }
    None
}
const MIN_BATCH: usize = 5;
pub const LIKED_BOOST: f64 = 1.5;
pub struct Batch {
    pub tracks: Vec<Track>,
    pub resolved: Vec<Resolved>,
    pub metrics: serde_json::Value,
}
pub fn diverse_top(pool: Vec<Candidate>, seed: &str, track_seed: bool) -> Vec<Candidate> {
    let mut counts = HashMap::<String, usize>::new();
    pool.into_iter()
        .filter(|c| {
            let artist = normalize(&c.artist);
            let n = counts.entry(artist.clone()).or_default();
            let cap = if track_seed && artist == normalize(seed) {
                3
            } else {
                4
            };
            if *n >= cap {
                return false;
            }
            *n += 1;
            true
        })
        .take(30)
        .collect()
}
const SOUND_ARTISTS: usize = 20;
pub async fn seed_fingerprint(
    provider: &mut impl crate::lastfm::SimilarityProvider,
    seed_artist: &str,
    seed_title: Option<&str>,
) -> super::sound::Fingerprint {
    let artist = match provider.artist_tags(seed_artist).await {
        Ok(v) => super::sound::fingerprint(&v, seed_artist),
        Err(_) => Default::default(),
    };
    let Some(title) = seed_title else {
        return artist;
    };
    let track = match provider.track_tags(seed_artist, title).await {
        Ok(v) => super::sound::fingerprint(&v, seed_artist),
        Err(_) => Default::default(),
    };
    if track.len() >= 3 {
        super::sound::blend(&track, &artist, 0.6)
    } else {
        artist
    }
}
pub async fn sound_filter(
    provider: &mut impl crate::lastfm::SimilarityProvider,
    seed_artist: &str,
    seed_title: Option<&str>,
    pool: Vec<Candidate>,
    groups: &[&HashSet<String>],
    a: f64,
) -> (Vec<Candidate>, HashMap<String, Option<f64>>) {
    let target = seed_fingerprint(provider, seed_artist, seed_title).await;
    let mut matches = HashMap::<String, Option<f64>>::new();
    if target.is_empty() {
        return (pool, matches);
    }
    let seed_key = normalize(seed_artist);
    matches.insert(seed_key.clone(), Some(1.));
    let budget = SOUND_ARTISTS / groups.len().max(1);
    let mut wanted: Vec<String> = vec![];
    let all = [None];
    let filters: Vec<Option<&HashSet<String>>> = if groups.is_empty() {
        all.to_vec()
    } else {
        groups.iter().map(|g| Some(*g)).collect()
    };
    for filter in filters {
        let mut taken = 0;
        for c in &pool {
            let key = normalize(&c.artist);
            if taken >= budget {
                break;
            }
            if filter.is_some_and(|g| !g.contains(&format!("{}|{}", key, normalize(&c.title)))) {
                continue;
            }
            if key == seed_key || wanted.iter().any(|w| normalize(w) == key) {
                continue;
            }
            wanted.push(c.artist.clone());
            taken += 1;
        }
    }
    for artist in wanted {
        let m = match provider.artist_tags(&artist).await {
            Ok(v) => super::sound::similarity(&target, &super::sound::fingerprint(&v, &artist)),
            Err(_) => None,
        };
        matches.insert(normalize(&artist), m);
    }
    let mut out: Vec<_> = pool
        .into_iter()
        .filter_map(|mut c| {
            let m = matches.get(&normalize(&c.artist)).copied().flatten();
            c.score = super::sound::adjust(c.score, m, a)?;
            Some(c)
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.artist.cmp(&b.artist))
            .then(a.title.cmp(&b.title))
    });
    (out, matches)
}
#[derive(Clone, Copy)]
pub struct BuildInput<'a> {
    pub seed: &'a Seed,
    pub adventurousness: f64,
    pub avoid_recent: bool,
    pub allow_seed_artist: bool,
    pub prefer_liked: bool,
    pub match_sound: bool,
    pub seen: &'a HashSet<String>,
    pub recent: &'a [Resolved],
    pub session: Option<i64>,
    pub steer: &'a [(String, String)],
    pub banned: &'a HashSet<String>,
}
pub async fn build(
    provider: &mut LastFm,
    api: &Scheduler,
    db: &Db,
    input: BuildInput<'_>,
) -> Result<Batch, String> {
    let first = build_once(provider, api, db, input).await;
    let thin = match &first {
        Ok(b) => b.tracks.len() < 15,
        Err(e) => e.starts_with("Not enough"),
    };
    if !thin || input.adventurousness >= 1. {
        return first;
    }
    let wider = BuildInput {
        adventurousness: (input.adventurousness + 0.25).min(1.),
        ..input
    };
    match (first, build_once(provider, api, db, wider).await) {
        (Ok(a), Ok(b)) => Ok(if b.tracks.len() > a.tracks.len() {
            b
        } else {
            a
        }),
        (Ok(a), Err(_)) => Ok(a),
        (Err(_), second) => second,
    }
}
async fn build_once(
    provider: &mut LastFm,
    api: &Scheduler,
    db: &Db,
    input: BuildInput<'_>,
) -> Result<Batch, String> {
    let BuildInput {
        seed,
        adventurousness: a,
        avoid_recent,
        allow_seed_artist,
        prefer_liked,
        match_sound,
        seen,
        recent,
        session,
        steer,
        banned: ban,
    } = input;
    let started = std::time::Instant::now();
    let calls = api.lane_calls(Priority::Radio);
    let lf = provider.network_calls;
    let hits = provider.cache_hits;
    let rh = provider
        .resolution_hits
        .load(std::sync::atomic::Ordering::Relaxed);
    let rr = provider
        .resolution_reads
        .load(std::sync::atomic::Ordering::Relaxed);
    let mut rng = rand::rngs::StdRng::seed_from_u64(rand::random());
    let mut pool = generate(provider, &seed.artist, seed.title.as_deref(), a, &mut rng).await?;
    let completed: Vec<_> = steer
        .iter()
        .cloned()
        .chain(completed_seeds(db, session)?)
        .take(3)
        .collect();
    let skips = session_skips(db, session)?;
    let mut anchor = HashSet::new();
    let mut evolved = HashSet::new();
    if !completed.is_empty() {
        for c in &mut pool {
            anchor.insert(format!("{}|{}", normalize(&c.artist), normalize(&c.title)));
        }
        for (artist, title) in &completed {
            let mut extra = generate(provider, artist, Some(title), a, &mut rng).await?;
            for c in &mut extra {
                evolved.insert(format!("{}|{}", normalize(&c.artist), normalize(&c.title)));
            }
            pool.extend(extra);
        }
    }
    let signals=db.read(|c|{let mut st=c.prepare("SELECT t.id,t.name,COALESCE(a.name,t.artists_display),t.primary_artist_id,EXISTS(SELECT 1 FROM library_item l WHERE l.kind='track' AND l.id=t.id),EXISTS(SELECT 1 FROM play_event e WHERE e.track_id=t.id),EXISTS(SELECT 1 FROM play_event e WHERE e.track_id=t.id AND e.started_at>?), (SELECT COUNT(*) FROM play_event e WHERE e.artist_id=t.primary_artist_id AND e.end_reason='completed') FROM track t LEFT JOIN artist a ON a.id=t.primary_artist_id")?;let rows=st.query_map([crate::lastfm::now_ms()-72*3600000],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,bool>(4)?,r.get::<_,bool>(5)?,r.get::<_,bool>(6)?,r.get::<_,i64>(7)?)))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
    let mut artists = HashMap::<String, f64>::new();
    for c in &pool {
        artists
            .entry(normalize(&c.artist))
            .and_modify(|v| *v = v.max(c.similarity))
            .or_insert(c.similarity);
    }
    for (_, title, artist, _, liked, _, _, _) in &signals {
        if *liked {
            if let Some(sim) = artists.get(&normalize(artist)) {
                pool.push(Candidate {
                    artist: artist.clone(),
                    title: title.clone(),
                    similarity: *sim,
                    listeners: 0.,
                    score: 0.,
                });
            }
        }
    }
    let mut songs = HashMap::<String, Candidate>::new();
    for c in pool {
        let key = format!("{}|{}", normalize(&c.artist), normalize(&c.title));
        songs
            .entry(key)
            .and_modify(|p| {
                p.similarity = p.similarity.max(c.similarity);
                p.listeners = p.listeners.max(c.listeners);
            })
            .or_insert(c);
    }
    let mut pool: Vec<_> = songs.into_values().collect();
    let max = pool.iter().map(|c| c.listeners).fold(0., f64::max);
    let known: HashSet<_> = signals
        .iter()
        .filter(|s| s.4 || s.7 >= 2)
        .map(|s| normalize(&s.2))
        .collect();
    let played: HashSet<_> = signals
        .iter()
        .filter(|s| s.5)
        .map(|s| format!("{}|{}", normalize(&s.2), normalize(&s.1)))
        .collect();
    let liked: HashSet<_> = signals
        .iter()
        .filter(|s| s.4)
        .map(|s| format!("{}|{}", normalize(&s.2), normalize(&s.1)))
        .collect();
    let excluded: HashSet<_> = signals
        .iter()
        .filter(|s| {
            avoid_recent && s.6
                || seen.contains(&format!("id:{}", s.0))
                || seen.contains(&format!("{}|{}", s.3, normalize(&s.1)))
        })
        .map(|s| format!("{}|{}", normalize(&s.2), normalize(&s.1)))
        .collect();
    pool.retain(|c| {
        (allow_seed_artist || normalize(&c.artist) != normalize(&seed.artist))
            && !banned(ban, &c.artist, None)
            && skips.get(&normalize(&c.artist)).copied().unwrap_or(0) < 2
            && !excluded.contains(&format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
    });
    for c in &mut pool {
        let pop = if max > 0. {
            (c.listeners + 1.).log10() / (max + 1.).log10()
        } else {
            0.
        };
        let k = known.contains(&normalize(&c.artist));
        let key = format!("{}|{}", normalize(&c.artist), normalize(&c.title));
        let u = !played.contains(&key);
        c.score = super::score::v1_score(c.similarity, pop, k, u, a)
            * 0.5f64.powi(skips.get(&normalize(&c.artist)).copied().unwrap_or(0) as i32)
            * if prefer_liked && liked.contains(&key) {
                LIKED_BOOST
            } else {
                1.
            };
    }
    pool.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.artist.cmp(&b.artist))
            .then(a.title.cmp(&b.title))
    });
    let sound = if match_sound {
        let (adjusted, matches) = sound_filter(
            provider,
            &seed.artist,
            seed.title.as_deref(),
            pool,
            &if anchor.is_empty() {
                vec![]
            } else {
                vec![&anchor, &evolved]
            },
            a,
        )
        .await;
        pool = adjusted;
        Some(matches)
    } else {
        None
    };
    let pool = if completed.is_empty() {
        diverse_top(pool, &seed.artist, seed.title.is_some())
    } else {
        let original = diverse_top(
            pool.iter()
                .filter(|c| {
                    anchor.contains(&format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
                })
                .cloned()
                .collect(),
            &seed.artist,
            seed.title.is_some(),
        );
        let evolving = diverse_top(
            pool.iter()
                .filter(|c| {
                    evolved.contains(&format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
                })
                .cloned()
                .collect(),
            &seed.artist,
            seed.title.is_some(),
        );
        let mut selected: Vec<_> = original.into_iter().take(15).collect();
        let mut keys: HashSet<_> = selected
            .iter()
            .map(|c| format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
            .collect();
        selected.extend(
            evolving
                .into_iter()
                .filter(|c| {
                    keys.insert(format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
                })
                .take(15),
        );
        selected
    };
    let attempted = pool.len();
    let mut resolved = vec![];
    let mut local = HashMap::<String, Vec<&str>>::new();
    for s in &signals {
        local
            .entry(format!("{}|{}", normalize(&s.2), normalize(&s.1)))
            .or_default()
            .push(s.0.as_str());
    }
    let mut local_resolved = 0;
    let recent_ids: HashSet<_> = signals
        .iter()
        .filter(|s| s.6)
        .map(|s| s.0.clone())
        .collect();
    for c in &pool {
        let local_ids: HashSet<_> = signals
            .iter()
            .filter(|s| {
                normalize(&s.2) == normalize(&c.artist)
                    && normalize(&s.1) == normalize(&c.title)
                    && crate::queue::valid_id(&s.3)
            })
            .map(|s| s.3.as_str())
            .collect();
        let local_identity = if local_ids.len() == 1 {
            local_ids.iter().next().copied()
        } else {
            None
        };
        let cached = match local
            .get(&format!("{}|{}", normalize(&c.artist), normalize(&c.title)))
            .filter(|ids| ids.len() == 1)
        {
            Some(ids) => db.track(ids[0])?.map(|t| Resolved {
                id: t.id.clone(),
                uri: t.uri(),
                artist_id: t.artist_id.clone(),
                artist: c.artist.clone(),
                title: t.name.clone(),
                album_id: t.album_id.clone().unwrap_or_else(|| t.id.clone()),
                isrc: t.isrc.clone(),
                confidence: 1.,
                score: c.score,
                track: Some(t),
            }),
            None => None,
        };
        let found = if cached.is_some() {
            local_resolved += 1;
            cached
        } else {
            match resolve_with_artist(
                provider,
                api,
                c,
                if normalize(&c.artist) == normalize(&seed.artist) {
                    Some(&seed.artist_id)
                } else {
                    local_identity
                },
            )
            .await
            {
                Ok(found) => found,
                Err(e) if e.contains("retry in") => None,
                Err(e) => return Err(e),
            }
        };
        if let Some(t) = found {
            if t.id != seed.id
                && !banned(ban, &t.artist, Some(&t.artist_id))
                && (!avoid_recent || !recent_ids.contains(&t.id))
                && !duplicate_keys(&t).iter().any(|k| seen.contains(k))
                && t.track.is_some()
            {
                resolved.push(t);
            }
        }
    }
    let exact = resolved.iter().filter(|t| t.confidence == 1.).count();
    let output = if anchor.is_empty() {
        station_with_context(
            resolved,
            a,
            &seed.artist,
            seed.title.is_some(),
            recent,
            15,
            &mut rng,
        )
    } else {
        let anchored = resolved
            .iter()
            .filter(|t| {
                anchor.contains(&format!("{}|{}", normalize(&t.artist), normalize(&t.title)))
            })
            .cloned()
            .collect();
        let evolving: Vec<_> = resolved
            .into_iter()
            .filter(|t| {
                evolved.contains(&format!("{}|{}", normalize(&t.artist), normalize(&t.title)))
            })
            .collect();
        let mut first = station_with_context(
            anchored,
            a,
            &seed.artist,
            seed.title.is_some(),
            recent,
            8,
            &mut rng,
        );
        let context: Vec<_> = recent.iter().chain(first.iter()).cloned().collect();
        let keys: HashSet<_> = first.iter().flat_map(duplicate_keys).collect();
        let evolving = evolving
            .into_iter()
            .filter(|t| !duplicate_keys(t).iter().any(|k| keys.contains(k)))
            .collect();
        let second = station_with_context(
            evolving,
            a,
            &seed.artist,
            seed.title.is_some(),
            &context,
            7,
            &mut rng,
        );
        first.extend(second);
        first
    };
    if output.len() < MIN_BATCH {
        return Err(
            "Not enough data for this seed. Try another seed or play the artist's albums.".into(),
        );
    }
    let sound_mean = sound.as_ref().map(|m| {
        let known: Vec<f64> = output
            .iter()
            .filter_map(|t| m.get(&normalize(&t.artist)).copied().flatten())
            .collect();
        known.iter().sum::<f64>() / known.len().max(1) as f64
    });
    let mut metrics = serde_json::json!({"attempted":attempted,"exact_resolved":exact,"exact_ratio":exact as f64/attempted.max(1) as f64,"size":output.len(),"spotify_calls":api.lane_calls(Priority::Radio)-calls,"lastfm_calls":provider.network_calls-lf,"similarity_cache_hits":provider.cache_hits-hits,"similarity_cache_hit_rate":(provider.cache_hits-hits) as f64/((provider.cache_hits-hits)+(provider.network_calls-lf)).max(1) as f64,"resolution_cache_hits":provider.resolution_hits.load(std::sync::atomic::Ordering::Relaxed)-rh,"resolution_cache_reads":provider.resolution_reads.load(std::sync::atomic::Ordering::Relaxed)-rr,"resolution_cache_hit_rate":(provider.resolution_hits.load(std::sync::atomic::Ordering::Relaxed)-rh) as f64/(provider.resolution_reads.load(std::sync::atomic::Ordering::Relaxed)-rr).max(1) as f64,"elapsed_ms":started.elapsed().as_millis(),"completed_seeds":completed.len(),"local_resolved":local_resolved});
    metrics["sound_match_mean"] = serde_json::json!(sound_mean);
    Ok(Batch {
        tracks: output.iter().filter_map(|t| t.track.clone()).collect(),
        resolved: output,
        metrics,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_db() -> Db {
        Db::open(&std::env::temp_dir().join(format!(
            "spotifolder-radio-{}.sqlite",
            rand::random::<u64>()
        )))
        .unwrap()
    }
    fn song(i: usize) -> Track {
        Track {
            id: format!("{i:022}"),
            name: format!("Song{i}"),
            artists: format!("Artist{i}, Guest"),
            artist_id: format!("artist{i}"),
            ..Default::default()
        }
    }
    fn running(session: i64) -> (Session, Queue) {
        let mut radio = Session::default();
        radio.status.seed = Some(Seed {
            kind: "track".into(),
            id: song(0).id,
            artist: "Artist0".into(),
            title: Some("Song0".into()),
            artist_id: "artist0".into(),
            track: Some(song(0)),
        });
        radio.status.session = Some(session);
        radio.status.state = "ready".into();
        radio.steer = vec![("Artist2".into(), "Song2".into())];
        radio.banned = ["artist9".to_string(), "id:artist9".to_string()].into();
        let mut queue = Queue::default();
        queue.start_radio(Some(song(0)), (1..4).map(song).collect(), session);
        queue.advance();
        (radio, queue)
    }
    #[test]
    fn station_survives_restart() {
        let db = fixture_db();
        let (radio, queue) = running(4);
        db.tracks(vec![song(7)]).unwrap();
        db.write(|c|{c.execute("INSERT INTO radio_session VALUES(4,'track','x',0.5,0)",[])?;c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES(?1,'artist7',0,100,200,'completed','radio',4)",[format!("{:022}",7)])?;Ok(())}).unwrap();
        save_station(&db, &radio, 1_000).unwrap();
        let mut restored = Session::default();
        assert!(resume_station(&db, &mut restored, &queue, 1_000 + 3_600_000).unwrap());
        assert_eq!(restored.status.session, Some(4));
        assert_eq!(restored.status.seed, radio.status.seed);
        assert_eq!(restored.status.state, "ready");
        assert!(restored.status.restored);
        assert_eq!(restored.steer, radio.steer);
        assert_eq!(restored.banned, radio.banned);
        for i in [0, 1, 3, 7] {
            assert!(restored.seen.contains(&format!("id:{}", song(i).id)));
        }
        assert_eq!(restored.recent.len(), 5);
        assert_eq!(restored.recent[0].artist, "Artist0");
        assert_eq!(restored.claim(3), Some(restored.generation));
    }
    #[test]
    fn station_is_dropped_when_stale_stopped_or_replaced() {
        let db = fixture_db();
        let (mut radio, queue) = running(4);
        save_station(&db, &radio, 0).unwrap();
        let mut restored = Session::default();
        assert!(!resume_station(&db, &mut restored, &queue, 25 * 3_600_000).unwrap());
        assert_eq!(db.setting(STATION_KEY).unwrap(), None);
        save_station(&db, &radio, 0).unwrap();
        let mut other = Queue::default();
        other.replace((5..8).map(song).collect());
        assert!(!resume_station(&db, &mut restored, &other, 1).unwrap());
        assert_eq!(db.setting(STATION_KEY).unwrap(), None);
        radio.status.session = None;
        db.set(STATION_KEY, "{}").unwrap();
        save_station(&db, &radio, 0).unwrap();
        assert_eq!(db.setting(STATION_KEY).unwrap(), None);
        assert!(!resume_station(&db, &mut restored, &queue, 1).unwrap());
        assert_eq!(restored.status.state, "idle");
    }
    #[test]
    fn completed_seeds_exclude_skips_stops_and_other_sessions() {
        let db = fixture_db();
        let tracks = (0..6)
            .map(|i| Track {
                id: format!("{i:022}"),
                name: format!("Song{i}"),
                artists: "Artist".into(),
                artist_id: "artist".into(),
                ..Default::default()
            })
            .collect();
        db.tracks(tracks).unwrap();
        db.write(|c|{c.execute("INSERT INTO radio_session VALUES(1,'artist','artist',0.5,0)",[])?;c.execute("INSERT INTO radio_session VALUES(2,'artist','artist',0.5,0)",[])?;for (i,why,session) in [(0,"completed",1),(1,"skipped",1),(2,"completed",1),(3,"stopped",1),(4,"completed",2),(5,"completed",1)]{c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES(?1,'artist',0,100,200,?2,'radio',?3)",rusqlite::params![format!("{i:022}"),why,session])?;}c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES('0000000000000000000000','artist',0,100,200,'skipped','radio',1)",[])?;Ok(())}).unwrap();
        assert_eq!(
            completed_seeds(&db, Some(1))
                .unwrap()
                .into_iter()
                .map(|s| s.1)
                .collect::<Vec<_>>(),
            vec!["Song5", "Song2"]
        );
    }
    #[tokio::test]
    async fn production_cache_build_refill_and_failure_preserve_queue() {
        use serde_json::json;
        let db = fixture_db();
        let mut provider = LastFm::production(db.clone()).unwrap();
        let cache = |kind: &str, key: String, value: serde_json::Value| {
            let kind = kind.to_string();
            db.write(move |c| {
                c.execute(
                    "INSERT OR REPLACE INTO similarity_cache VALUES('lastfm',?1,?2,?3,?4)",
                    rusqlite::params![kind, key, value.to_string(), crate::lastfm::now_ms()],
                )?;
                Ok(())
            })
            .unwrap();
        };
        cache(
            "artist.getSimilar",
            json!(["seed", null]).to_string(),
            json!({"similarartists":{"artist":(0..8).map(|i|json!({"name":format!("Artist{i}"),"match":"0.9"})).collect::<Vec<_>>()}}),
        );
        let mut tracks = vec![];
        for a in 0..9 {
            let artist = if a == 8 {
                "Seed".into()
            } else {
                format!("Artist{a}")
            };
            let rows = (0..12)
                .map(|i| json!({"name":format!("Song{i}"),"listeners":1000-i*10}))
                .collect::<Vec<_>>();
            cache(
                "artist.getTopTracks",
                json!([artist.to_lowercase(), null]).to_string(),
                json!({"toptracks":{"track":rows}}),
            );
            for i in 0..12 {
                let t = Track {
                    id: format!("{:022}", a * 100 + i),
                    name: format!("Song{i}"),
                    artists: artist.clone(),
                    artist_id: format!("artist{a}"),
                    album_id: Some(format!("album{a}-{i}")),
                    duration_ms: 200000,
                    ..Default::default()
                };
                let r = Resolved {
                    track: Some(t.clone()),
                    id: t.id.clone(),
                    uri: t.uri(),
                    artist_id: t.artist_id.clone(),
                    artist: artist.clone(),
                    title: t.name.clone(),
                    album_id: t.album_id.clone().unwrap(),
                    isrc: None,
                    confidence: 1.,
                    score: 0.,
                };
                provider
                    .save_resolution(
                        &format!("t|{}|{}|unbound", normalize(&artist), normalize(&t.name)),
                        &json!(r),
                    )
                    .unwrap();
                tracks.push(t);
            }
        }
        db.tracks(tracks).unwrap();
        for a in 0..8 {
            let artist = format!("Artist{a}");
            cache(
                "artist.getSimilar",
                json!([artist.to_lowercase(), null]).to_string(),
                json!({"similarartists":{"artist":(0..8).map(|i|json!({"name":format!("Artist{i}"),"match":"0.9"})).collect::<Vec<_>>()}}),
            );
            for i in 0..12 {
                cache(
                    "track.getSimilar",
                    json!([artist.to_lowercase(), format!("song{i}")]).to_string(),
                    json!({"similartracks":{"track":[]}}),
                );
            }
        }
        let api = Scheduler::with_budget(crate::auth::Auth::new(), 0);
        let seed = Seed {
            kind: "artist".into(),
            id: "9999999999999999999999".into(),
            artist: "Seed".into(),
            artist_id: "seedid".into(),
            title: None,
            track: None,
        };
        let mut seen = HashSet::new();
        let mut recent = vec![];
        let first = build(
            &mut provider,
            &api,
            &db,
            BuildInput {
                seed: &seed,
                adventurousness: 0.5,
                avoid_recent: true,
                allow_seed_artist: false,
                prefer_liked: true,
                match_sound: false,
                seen: &seen,
                recent: &recent,
                session: None,
                steer: &[],
                banned: &HashSet::new(),
            },
        )
        .await
        .unwrap();
        assert_eq!(first.tracks.len(), 15);
        assert!(first.resolved.iter().all(|t| t.artist != "Seed"));
        for t in &first.resolved {
            seen.extend(duplicate_keys(t));
        }
        db.write({let completed=first.resolved.iter().take(3).map(|t|(t.id.clone(),t.artist_id.clone())).collect::<Vec<_>>();move|c|{c.execute("INSERT INTO radio_session VALUES(1,'artist','seedid',0.5,0)",[])?;for (id,artist) in completed{c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES(?1,?2,0,200000,200000,'completed','radio',1)",rusqlite::params![id,artist])?;}Ok(())}}).unwrap();
        recent.extend(first.resolved);
        let second = build(
            &mut provider,
            &api,
            &db,
            BuildInput {
                seed: &seed,
                adventurousness: 0.5,
                avoid_recent: true,
                allow_seed_artist: false,
                prefer_liked: true,
                match_sound: false,
                seen: &seen,
                recent: &recent,
                session: Some(1),
                steer: &[],
                banned: &HashSet::new(),
            },
        )
        .await
        .unwrap();
        assert_eq!(second.tracks.len(), 15);
        assert!(second
            .resolved
            .iter()
            .all(|t| duplicate_keys(t).iter().all(|k| !seen.contains(k))));
        assert_eq!(api.calls(), 0);
        assert_eq!(provider.network_calls, 0);
        db.write(|c| {
            for i in 0..2 {
                c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES(?1,'artist1',0,5000,200000,'skipped','radio',1)", [format!("{:022}", 100 + i)])?;
            }
            Ok(())
        })
        .unwrap();
        let steered = build(
            &mut provider,
            &api,
            &db,
            BuildInput {
                seed: &seed,
                adventurousness: 0.5,
                avoid_recent: true,
                allow_seed_artist: false,
                prefer_liked: true,
                match_sound: false,
                seen: &HashSet::new(),
                recent: &[],
                session: Some(1),
                steer: &[],
                banned: &HashSet::from(["artist2".to_string()]),
            },
        )
        .await
        .unwrap();
        assert!(steered.tracks.len() >= MIN_BATCH);
        assert!(steered
            .resolved
            .iter()
            .all(|t| t.artist != "Artist1" && t.artist != "Artist2"));
        let mut q = crate::queue::Queue::default();
        q.replace(first.tracks);
        q.append(second.tracks, false);
        let before = serde_json::to_string(&q).unwrap();
        for t in &second.resolved {
            seen.extend(duplicate_keys(t));
        }
        for i in 0..800 {
            seen.insert(format!("id:{i:022}"));
        }
        assert!(build(
            &mut provider,
            &api,
            &db,
            BuildInput {
                seed: &seed,
                adventurousness: 0.5,
                avoid_recent: true,
                allow_seed_artist: false,
                prefer_liked: true,
                match_sound: false,
                seen: &seen,
                recent: &recent,
                session: None,
                steer: &[],
                banned: &HashSet::new(),
            }
        )
        .await
        .is_err());
        assert_eq!(serde_json::to_string(&q).unwrap(), before);
    }
    struct Tagged;
    impl crate::lastfm::SimilarityProvider for Tagged {
        async fn similar_tracks(&mut self, _: &str, _: &str) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
        async fn similar_artists(&mut self, _: &str) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
        async fn top_tracks(&mut self, _: &str) -> Result<serde_json::Value, String> {
            Ok(serde_json::Value::Null)
        }
        async fn artist_tags(&mut self, artist: &str) -> Result<serde_json::Value, String> {
            let tags = match artist {
                "Deftones" => vec![
                    ("alternative metal", 100),
                    ("shoegaze", 50),
                    ("nu metal", 70),
                ],
                "Hum" => vec![
                    ("shoegaze", 100),
                    ("alternative metal", 40),
                    ("space rock", 60),
                ],
                "Popstar" => vec![("pop", 100), ("dance", 80)],
                _ => return Err("Last.fm API error 6".into()),
            };
            Ok(
                serde_json::json!({"toptags":{"tag":tags.iter().map(|(n,c)|serde_json::json!({"name":n,"count":c})).collect::<Vec<_>>()}}),
            )
        }
    }
    fn candidate(artist: &str, score: f64) -> Candidate {
        Candidate {
            artist: artist.into(),
            title: format!("{artist} song"),
            similarity: score,
            listeners: 0.,
            score,
        }
    }
    #[tokio::test]
    async fn sound_filter_drops_genre_jumps_and_ranks_matches_first() {
        let pool = vec![
            candidate("Popstar", 0.9),
            candidate("Unknown", 0.6),
            candidate("Hum", 0.55),
        ];
        let (out, matches) = sound_filter(&mut Tagged, "Deftones", None, pool, &[], 0.25).await;
        let names: Vec<_> = out.iter().map(|c| c.artist.as_str()).collect();
        assert_eq!(names, ["Hum", "Unknown"]);
        assert!(matches["hum"].unwrap() > 0.3);
        assert_eq!(matches["popstar"], Some(0.));
        assert_eq!(matches["unknown"], None);
        let (wide, _) = sound_filter(
            &mut Tagged,
            "Deftones",
            None,
            vec![candidate("Popstar", 0.9)],
            &[],
            1.,
        )
        .await;
        assert_eq!(wide.len(), 1);
    }
    #[test]
    fn bans_match_by_name_or_id() {
        let set = HashSet::from(["the marias".to_string(), "id:abc".to_string()]);
        assert!(banned(&set, "The Marías", None));
        assert!(banned(&set, "Someone", Some("abc")));
        assert!(!banned(&set, "Someone", Some("xyz")));
    }
    #[test]
    fn one_build_and_generation_cancellation() {
        let mut s = Session::default();
        s.status.session = Some(1);
        s.status.state = "ready".into();
        assert!(s.claim(5).is_none());
        let g = s.claim(4).unwrap();
        assert!(s.claim(0).is_none());
        assert!(s.accepts(g));
        s.stop();
        assert!(!s.accepts(g));
        assert!(s.claim(0).is_none());
        s.status.state = "error".into();
        s.retries = 3;
        assert!(s.claim(0).is_none());
        s.retries = 1;
        s.retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert!(s.claim(0).is_none());
    }
    #[test]
    fn diversity_preserves_resolution_slots() {
        let mut pool = vec![];
        for artist in ["seed", "a", "b", "c", "d", "e", "f", "g", "h"] {
            for i in 0..20 {
                pool.push(Candidate {
                    artist: artist.into(),
                    title: i.to_string(),
                    similarity: 1.,
                    listeners: 0.,
                    score: 1.,
                });
            }
        }
        let out = diverse_top(pool, "seed", true);
        assert_eq!(out.len(), 30);
        assert_eq!(out.iter().filter(|c| c.artist == "seed").count(), 3);
    }
}
