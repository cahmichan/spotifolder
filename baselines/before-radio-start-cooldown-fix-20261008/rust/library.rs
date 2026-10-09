//! Cache-first library and catalogue. All network reads use the shared scheduler.
use crate::{
    db::Db,
    lastfm::now_ms,
    queue::{valid_id, Track},
    spotify::{
        client::{track, Client},
        Method, Priority,
    },
};
use rusqlite::params;
use std::hash::{Hash, Hasher};
#[cfg(test)]
type FixtureResponses =
    std::collections::VecDeque<(String, usize, std::result::Result<Value, String>)>;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

pub struct Library {
    pub db: Db,
    pub client: Client,
    sync: tokio::sync::Mutex<()>,
    collections: tokio::sync::Mutex<()>,
    searches: Mutex<HashMap<String, (i64, Value)>>,
    hits: AtomicU64,
    last_sync: AtomicU64,
    #[cfg(test)]
    responses: Mutex<Option<FixtureResponses>>,
}
fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}
fn items(v: &Value) -> Vec<Value> {
    v["items"].as_array().cloned().unwrap_or_default()
}
pub fn normalize_query(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn page_items(v: &Value) -> Result<Vec<Value>, String> {
    if v.get("next").is_none() || !v["total"].is_number() {
        return Err("Incomplete Spotify page; cached data was preserved".into());
    }
    v["items"]
        .as_array()
        .cloned()
        .ok_or_else(|| "Incomplete Spotify items; cached data was preserved".into())
}
fn image(v: &Value) -> Value {
    v["images"]
        .as_array()
        .and_then(|a| a.last())
        .map(|i| i["url"].clone())
        .unwrap_or(Value::Null)
}
fn large_image(v: &Value) -> Option<&str> {
    v["images"]
        .as_array()?
        .iter()
        .min_by_key(|i| i["width"].as_i64().unwrap_or(300).abs_diff(300))
        .and_then(|i| i["url"].as_str())
}
pub fn card(v: &Value, kind: &str) -> Value {
    json!({"id":v["id"],"name":v["name"],"kind":kind,"image":if kind=="track" {image(&v["album"])}else{image(v)},"subtitle":if kind=="playlist" {text(&v["owner"],"display_name")} else {v["artists"].as_array().map(|a| a.iter().map(|a|text(a,"name")).collect::<Vec<_>>().join(", ")).unwrap_or_default()}})
}
impl Library {
    pub fn new(db: Db, client: Client) -> Self {
        Self {
            db,
            client,
            sync: tokio::sync::Mutex::new(()),
            collections: tokio::sync::Mutex::new(()),
            searches: Mutex::new(HashMap::new()),
            hits: AtomicU64::new(0),
            last_sync: AtomicU64::new(0),
            #[cfg(test)]
            responses: Mutex::new(None),
        }
    }
    pub fn reset_sync(&self) {
        self.last_sync.store(0, Ordering::Relaxed);
    }
    pub fn diagnostics(&self) -> Value {
        json!({"cache_hits":self.hits.load(Ordering::Relaxed),"search_entries":self.searches.lock().unwrap().len()})
    }
    fn hit(&self) {
        self.hits.fetch_add(1, Ordering::Relaxed);
    }
    async fn get(
        &self,
        path: &str,
        query: Vec<(String, String)>,
        priority: Priority,
    ) -> Result<Value, String> {
        #[cfg(test)]
        if let Some(responses) = self.responses.lock().unwrap().as_mut() {
            let (expected, offset, response) =
                responses.pop_front().expect("Unexpected library request");
            assert_eq!(path, expected);
            assert_eq!(
                query
                    .iter()
                    .find(|(k, _)| k == "offset")
                    .and_then(|(_, v)| v.parse::<usize>().ok())
                    .unwrap_or(0),
                offset
            );
            return response;
        }
        self.client
            .scheduler
            .request(priority, Method::GET, path, query, None)
            .await
    }
    async fn pages(&self, path: &str, priority: Priority) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let page = self
                .get(
                    path,
                    vec![
                        ("limit".into(), "50".into()),
                        ("offset".into(), offset.to_string()),
                    ],
                    priority,
                )
                .await?;
            let rows = page_items(&page)?;
            let n = rows.len();
            out.extend(rows);
            if page["next"].is_null() {
                return Ok(out);
            }
            if n == 0 || offset > 100000 {
                return Err("Invalid pagination response".into());
            }
            offset += n;
        }
    }
    fn cache_json(&self, key: &str, value: &Value) -> Result<(), String> {
        self.db.set(key, &value.to_string())
    }
    fn cached_json(&self, key: &str) -> Result<Option<Value>, String> {
        Ok(self
            .db
            .setting(key)?
            .and_then(|s| serde_json::from_str(&s).ok()))
    }
    pub fn snapshot(&self) -> Result<Value, String> {
        self.hit();
        let playlists=self.db.read(|c| {let mut s=c.prepare("SELECT id,name,owner_name,image_url,item_count,items_readable,snapshot_id FROM playlist ORDER BY sort_order")?; let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"subtitle":r.get::<_,Option<String>>(2)?,"image":r.get::<_,Option<String>>(3)?,"count":r.get::<_,Option<i64>>(4)?,"readable":r.get::<_,bool>(5)?,"kind":"playlist","snapshot_id":r.get::<_,String>(6)?})))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
        let liked = self.db.read(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM library_item WHERE kind='track'",
                [],
                |r| r.get::<_, i64>(0),
            )
        })?;
        let albums=self.db.read(|c|{let mut s=c.prepare("SELECT a.id,a.name,a.artists_display,a.image_url FROM album a JOIN library_item l ON l.kind='album' AND l.id=a.id ORDER BY l.added_at DESC")?;let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"subtitle":r.get::<_,String>(2)?,"image":r.get::<_,Option<String>>(3)?,"kind":"album"})))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
        let revision = self.db.read(|c| {
            let mut s =
                c.prepare("SELECT id,added_at FROM library_item WHERE kind='track' ORDER BY id")?;
            let mut rows = s.query([])?;
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            while let Some(r) = rows.next()? {
                r.get::<_, String>(0)?.hash(&mut hash);
                r.get::<_, i64>(1)?.hash(&mut hash);
            }
            Ok(hash.finish().to_string())
        })?;
        Ok(json!({"playlists":playlists,"liked":liked,"liked_revision":revision,"albums":albums}))
    }
    pub async fn sync(&self) -> Result<bool, String> {
        let _lock = self.sync.lock().await;
        let now = now_ms();
        let last = self.last_sync.load(Ordering::Relaxed) as i64;
        if now - last < 600000 {
            return Ok(false);
        }
        self.last_sync.store(now as u64, Ordering::Relaxed);
        let before = self.snapshot()?;
        let me = self.get("/me", vec![], Priority::Sync).await?;
        self.db.set("user_id", &text(&me, "id"))?;
        let rows = self.pages("/me/playlists", Priority::Sync).await?;
        self.store_playlists(rows, &text(&me, "id"))?;
        self.sync_saved("track", "/me/tracks").await?;
        self.sync_saved("album", "/me/albums").await?;
        self.last_sync.store(now as u64, Ordering::Relaxed);
        Ok(before != self.snapshot()?)
    }
    fn store_playlists(&self, rows: Vec<Value>, user: &str) -> Result<(), String> {
        let user = user.to_string();
        self.db.write(move|c|{let tx=c.transaction()?;tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS seen_playlist(id TEXT PRIMARY KEY); DELETE FROM seen_playlist;")?;
            for (i,v) in rows.iter().enumerate(){let id=text(v,"id");if !valid_id(&id){continue}
                tx.execute("INSERT INTO seen_playlist VALUES(?)",[&id])?;
                let readable=!user.is_empty() && text(&v["owner"],"id")==user || v["collaborative"].as_bool()==Some(true);
                tx.execute("INSERT INTO playlist VALUES(?1,?2,?3,?4,?5,?6,?7,NULL,?8) ON CONFLICT(id) DO UPDATE SET name=excluded.name,owner_name=excluded.owner_name,image_url=excluded.image_url,snapshot_id=excluded.snapshot_id,item_count=excluded.item_count,items_readable=excluded.items_readable,sort_order=excluded.sort_order",params![id,text(v,"name"),text(&v["owner"],"display_name"),image(v).as_str(),text(v,"snapshot_id"),v["items"]["total"].as_i64().or(v["tracks"]["total"].as_i64()),readable,i as i64])?;
            } tx.execute("DELETE FROM playlist WHERE id NOT IN (SELECT id FROM seen_playlist)",[])?;tx.commit()})
    }
    async fn sync_saved(&self, kind: &str, path: &str) -> Result<(), String> {
        let mut offset = 0;
        let mut rows = Vec::new();
        let total;
        let resource = if kind == "track" {
            "liked_tracks"
        } else {
            "saved_albums"
        };
        let cursor = self
            .db
            .read(|c| {
                use rusqlite::OptionalExtension;
                c.query_row(
                    "SELECT cursor FROM sync_state WHERE resource=?",
                    [resource],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()
            })?
            .flatten();
        let known: HashMap<String, String> = cursor
            .and_then(|s| serde_json::from_str(&s).ok())
            .or(self
                .cached_json(&format!("boundaries:{kind}"))?
                .and_then(|v| serde_json::from_value(v).ok()))
            .unwrap_or_default();
        loop {
            let p = self
                .get(
                    path,
                    vec![
                        ("limit".into(), "50".into()),
                        ("offset".into(), offset.to_string()),
                    ],
                    Priority::Sync,
                )
                .await?;
            let page = page_items(&p)?;
            let n = page.len();
            let boundary = page.iter().any(|v| {
                !text(v, "added_at").is_empty()
                    && known.get(&text(&v[kind], "id")) == Some(&text(v, "added_at"))
            });
            rows.extend(page);
            if boundary || p["next"].is_null() {
                total = p["total"].as_i64().unwrap_or(rows.len() as i64);
                break;
            }
            if n == 0 || offset > 100000 {
                return Err("Invalid saved library pagination".into());
            }
            offset += n;
        }
        self.store_saved(kind, rows.clone(), false)?;
        let count = self.db.read(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM library_item WHERE kind=?",
                [kind],
                |r| r.get::<_, i64>(0),
            )
        })?;
        let key = format!("reconcile:{kind}");
        let last = self
            .db
            .setting(&key)?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let full = count != total && now_ms() - last >= 86400000;
        if full {
            self.db.set(&key, &now_ms().to_string())?;
            rows = self.pages(path, Priority::Sync).await?;
            self.store_saved(kind, rows.clone(), true)?;
        }
        let mut boundaries = if full { HashMap::new() } else { known };
        for v in rows {
            boundaries.insert(text(&v[kind], "id"), text(&v, "added_at"));
        }
        let cursor = json!(boundaries).to_string();
        self.db.write(move|c|{c.execute("INSERT INTO sync_state VALUES(?1,?2,?3,?4) ON CONFLICT(resource) DO UPDATE SET cursor=excluded.cursor,total=excluded.total,synced_at=excluded.synced_at",params![resource,cursor,total,now_ms()])?;Ok(())})?;
        Ok(())
    }
    fn store_saved(&self, kind: &str, rows: Vec<Value>, full: bool) -> Result<(), String> {
        self.metadata(
            &rows.iter().map(|v| v[kind].clone()).collect::<Vec<_>>(),
            kind,
        )?;
        let kind = kind.to_string();
        self.db.write(move|c|{let tx=c.transaction()?;if full{tx.execute("DELETE FROM library_item WHERE kind=?",[&kind])?;}
            for v in rows {let id=text(&v[&kind],"id");if valid_id(&id){tx.execute("INSERT INTO library_item VALUES(?1,?2,?3) ON CONFLICT(kind,id) DO UPDATE SET added_at=excluded.added_at",params![kind,id,timestamp(&text(&v,"added_at"))])?;}}
            tx.commit()})
    }
    fn metadata(&self, rows: &[Value], kind: &str) -> Result<(), String> {
        if kind == "track" {
            self.db.tracks(
                rows.iter()
                    .filter_map(|v| track(v, &v["album"]).ok())
                    .collect(),
            )?;
        }
        let mut albums = Vec::new();
        let mut artists = Vec::new();
        for v in rows {
            if kind == "album" {
                albums.push(v.clone())
            }
            if kind == "track" {
                albums.push(v["album"].clone())
            }
            if kind == "artist" {
                artists.push(v.clone())
            }
            if let Some(a) = v["artists"].as_array() {
                artists.extend(a.clone())
            }
        }
        self.db.write(move|c|{let tx=c.transaction()?;for v in albums{let id=text(&v,"id");if !valid_id(&id){continue} let card=card(&v,"album");if let Some(url)=large_image(&v){tx.execute("INSERT INTO setting VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![format!("album_artwork:{id}"),url])?;}tx.execute("INSERT INTO album VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET name=excluded.name,artists_display=excluded.artists_display,image_url=COALESCE(excluded.image_url,album.image_url),fetched_at=excluded.fetched_at",params![id,text(&v,"name"),text(&card,"subtitle"),image(&v).as_str(),text(&v,"release_date").get(..4).and_then(|s|s.parse::<i64>().ok()),now_ms()])?;}
            for v in artists{let id=text(&v,"id");if !valid_id(&id){continue}tx.execute("INSERT INTO artist VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,image_url=COALESCE(excluded.image_url,artist.image_url),fetched_at=excluded.fetched_at",params![id,text(&v,"name"),normalize_query(&text(&v,"name")),image(&v).as_str(),now_ms()])?;}tx.commit()})
    }
    pub fn local_search(&self, q: &str) -> Result<Value, String> {
        let q = normalize_query(q);
        if q.chars().count() < 2 {
            return Ok(json!([]));
        }
        // Scan names in library order; hydrate metadata only for the ten matches.
        // Rust normalization preserves Unicode and whitespace semantics.
        let tracks=self.db.read(|c| {
            let mut scan=c.prepare("SELECT t.id,t.name,t.artists_display FROM track t JOIN library_item l ON l.kind='track' AND t.id=l.id ORDER BY l.added_at DESC")?;
            let mut rows=scan.query([])?;
            let mut ids=Vec::new();
            while let Some(row)=rows.next()? {
                let name:String=row.get(1)?;let artist:String=row.get(2)?;
                if normalize_query(&format!("{name} {artist}")).contains(&q) {
                    ids.push(row.get::<_,String>(0)?);
                    if ids.len()==10 {break;}
                }
            }
            let mut full=c.prepare("SELECT * FROM track WHERE id=?")?;
            ids.iter().map(|id|full.query_row([id],|r|Ok(Track{id:r.get(0)?,name:r.get(1)?,artists:r.get(3)?,artist_id:r.get(4)?,album_id:r.get(5)?,album:r.get(6)?,image:r.get(7)?,duration_ms:r.get::<_,Option<u64>>(8)?.unwrap_or(0),isrc:r.get(9)?}))).collect::<rusqlite::Result<Vec<_>>>()
        })?;
        let playlists=self.db.read(|c| {let mut s=c.prepare("SELECT id,name,owner_name,image_url,item_count,items_readable,snapshot_id FROM playlist ORDER BY sort_order")?;let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"subtitle":r.get::<_,Option<String>>(2)?,"image":r.get::<_,Option<String>>(3)?,"count":r.get::<_,Option<i64>>(4)?,"readable":r.get::<_,bool>(5)?,"kind":"playlist","snapshot_id":r.get::<_,String>(6)?})))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
        let mut out = Vec::new();
        for t in tracks {
            if normalize_query(&format!("{} {}", t.name, t.artists)).contains(&q) {
                out.push(json!({"kind":"track","id":t.id,"name":t.name,"subtitle":t.artists,"image":t.image,"track":t}));
                if out.len() == 10 {
                    break;
                }
            }
        }
        for v in playlists {
            if normalize_query(&text(&v, "name")).contains(&q) {
                out.push(v);
                if out.len() == 20 {
                    break;
                }
            }
        }
        Ok(json!(out))
    }
    pub async fn search(&self, q: &str) -> Result<Value, String> {
        let key = normalize_query(q);
        if key.chars().count() < 2 {
            return Ok(json!({}));
        }
        if key.len() > 500 {
            return Err("Search is too long".into());
        }
        if let Some((at, v)) = self.searches.lock().unwrap().get(&key) {
            if now_ms() - at < 600000 {
                self.hit();
                return Ok(v.clone());
            }
        }
        let v = self
            .get(
                "/search",
                vec![
                    ("q".into(), q.trim().into()),
                    ("type".into(), "track,artist,album,playlist".into()),
                    ("limit".into(), "10".into()),
                ],
                Priority::Interactive,
            )
            .await?;
        let mut out = json!({});
        for (plural, kind) in [
            ("tracks", "track"),
            ("artists", "artist"),
            ("albums", "album"),
            ("playlists", "playlist"),
        ] {
            let rows = items(&v[plural]);
            self.metadata(&rows, kind)?;
            out[plural] = json!(rows
                .iter()
                .filter(|v| valid_id(&text(v, "id"))
                    && (kind != "track" || track(v, &v["album"]).is_ok()))
                .take(10)
                .map(|v| {
                    let mut c = card(v, kind);
                    if kind == "track" {
                        c["track"] = serde_json::to_value(track(v, &v["album"]).unwrap()).unwrap();
                    }
                    c
                })
                .collect::<Vec<_>>());
        }
        let mut cache = self.searches.lock().unwrap();
        cache.retain(|_, (at, _)| now_ms() - *at < 600000);
        if cache.len() >= 100 {
            cache.clear()
        }
        cache.insert(key, (now_ms(), out.clone()));
        Ok(out)
    }
    pub fn tracks(&self, kind: &str, id: &str) -> Result<Vec<Track>, String> {
        let sql=match kind{"liked"=>"SELECT t.* FROM track t JOIN library_item l ON l.kind='track' AND t.id=l.id ORDER BY l.added_at DESC", "playlist"=>"SELECT t.* FROM playlist_item p JOIN track t ON t.id=p.track_id WHERE p.playlist_id=? ORDER BY p.position",_=>return self.cached_json(&format!("album_tracks:{id}")).map(|v|v.and_then(|v|serde_json::from_value(v).ok()).unwrap_or_default())};
        self.db.read(|c| {
            let mut s = c.prepare(sql)?;
            let map = |r: &rusqlite::Row<'_>| {
                Ok(Track {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    artists: r.get(3)?,
                    artist_id: r.get(4)?,
                    album_id: r.get(5)?,
                    album: r.get(6)?,
                    image: r.get(7)?,
                    duration_ms: r.get::<_, Option<u64>>(8)?.unwrap_or(0),
                    isrc: r.get(9)?,
                })
            };
            let rows = if kind == "liked" {
                s.query_map([], map)?
            } else {
                s.query_map([id], map)?
            };
            rows.collect()
        })
    }
    pub fn cached_collection(&self, kind: &str, id: &str) -> Result<Value, String> {
        self.hit();
        let header = if kind == "liked" {
            json!({"name":"Liked Songs","readable":true})
        } else if kind == "playlist" {
            self.db.read(|c|{use rusqlite::OptionalExtension;c.query_row("SELECT name,items_readable,image_url FROM playlist WHERE id=?",[id],|r|Ok(json!({"name":r.get::<_,String>(0)?,"readable":r.get::<_,bool>(1)?,"image":r.get::<_,Option<String>>(2)?}))).optional()})?.unwrap_or(json!({"name":"Playlist","readable":false}))
        } else {
            json!({"name":"Album","readable":true})
        };
        Ok(
            json!({"tracks":if header["readable"]==false {Vec::<Track>::new()}else{self.tracks(kind,id)?},"header":header}),
        )
    }
    pub async fn collection(&self, kind: &str, id: &str) -> Result<Value, String> {
        if kind == "liked" {
            return self.cached_collection(kind, id);
        }
        if !valid_id(id) {
            return Err("Invalid collection ID".into());
        }
        let _lock = self.collections.lock().await;
        if kind == "album" {
            let key = format!("album_tracks:{id}");
            if self.cached_json(&key)?.is_none() {
                let tracks = self.client.album(id).await?;
                self.db.tracks(tracks.clone())?;
                self.cache_json(&key, &json!(tracks))?;
            } else {
                self.hit();
            }
            return self.cached_collection(kind, id);
        }
        if kind != "playlist" {
            return Err("Unknown collection".into());
        }
        let state = self.db.read(|c| {
            use rusqlite::OptionalExtension;
            c.query_row(
                "SELECT items_readable,snapshot_id,items_snapshot_id FROM playlist WHERE id=?",
                [id],
                |r| {
                    Ok((
                        r.get::<_, bool>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
        })?;
        let (readable, snapshot, cached) = match state {
            Some(s) => s,
            None => {
                let v = self
                    .get(&format!("/playlists/{id}"), vec![], Priority::Interactive)
                    .await?;
                let user = self.db.setting("user_id")?.unwrap_or_default();
                let readable = v["collaborative"].as_bool() == Some(true)
                    || (!user.is_empty() && text(&v["owner"], "id") == user);
                let snap = text(&v, "snapshot_id");
                let owned = self.db.setting("user_id")?.unwrap_or_default();
                self.upsert_playlist(v, &owned)?;
                (readable, snap, None)
            }
        };
        if readable && (snapshot.is_empty() || cached.as_deref() != Some(&snapshot)) {
            let rows = match self
                .pages(&format!("/playlists/{id}/items"), Priority::Interactive)
                .await
            {
                Ok(rows) => rows,
                Err(e) if e.contains("HTTP 403") => {
                    let playlist_id = id.to_string();
                    self.db.write(move |c| {
                        c.execute(
                            "UPDATE playlist SET items_readable=0 WHERE id=?",
                            [playlist_id],
                        )?;
                        Ok(())
                    })?;
                    return self.cached_collection(kind, id);
                }
                Err(e) => return Err(e),
            };
            let tracks: Vec<_> = rows
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    track(&v["item"], &v["item"]["album"])
                        .ok()
                        .map(|t| (i, t, timestamp(&text(v, "added_at"))))
                })
                .collect();
            self.metadata(
                &rows.iter().map(|v| v["item"].clone()).collect::<Vec<_>>(),
                "track",
            )?;
            let id = id.to_string();
            self.db.write(move |c| {
                let tx = c.transaction()?;
                tx.execute("DELETE FROM playlist_item WHERE playlist_id=?", [&id])?;
                for (i, t, at) in tracks {
                    tx.execute(
                        "INSERT INTO playlist_item VALUES(?1,?2,?3,?4)",
                        params![id, i as i64, t.id, at],
                    )?;
                }
                tx.execute(
                    "UPDATE playlist SET items_snapshot_id=? WHERE id=? AND snapshot_id=?",
                    params![snapshot, id, snapshot],
                )?;
                tx.commit()
            })?;
        } else {
            self.hit();
        }
        self.cached_collection(kind, id)
    }
    fn upsert_playlist(&self, v: Value, user: &str) -> Result<(), String> {
        let user = user.to_string();
        self.db.write(move|c|{c.execute("INSERT INTO playlist VALUES(?1,?2,?3,?4,?5,?6,?7,NULL,999999) ON CONFLICT(id) DO UPDATE SET name=excluded.name,snapshot_id=excluded.snapshot_id,items_readable=excluded.items_readable",params![text(&v,"id"),text(&v,"name"),text(&v["owner"],"display_name"),image(&v).as_str(),text(&v,"snapshot_id"),v["items"]["total"].as_i64(),!user.is_empty() && text(&v["owner"],"id")==user||v["collaborative"].as_bool()==Some(true)])?;Ok(())})
    }
    pub async fn artist(&self, id: &str) -> Result<Value, String> {
        if !valid_id(id) {
            return Err("Invalid artist ID".into());
        }
        let key = format!("artist_view:{id}");
        if let Some(v) = self.cached_json(&key)? {
            if now_ms() - v["fetched_at"].as_i64().unwrap_or(now_ms()) < 90 * 86400000 {
                self.hit();
                return Ok(v);
            }
        }
        let artist = self
            .get(&format!("/artists/{id}"), vec![], Priority::Interactive)
            .await?;
        let albums = self
            .pages(&format!("/artists/{id}/albums"), Priority::Interactive)
            .await?;
        self.metadata(std::slice::from_ref(&artist), "artist")?;
        self.metadata(&albums, "album")?;
        let v = json!({"fetched_at":now_ms(),"artist":card(&artist,"artist"),"albums":albums.iter().map(|v|card(v,"album")).collect::<Vec<_>>()});
        self.cache_json(&key, &v)?;
        Ok(v)
    }
}
// UTC ISO-8601 -> Unix milliseconds, consistent with existing local like writes.
fn timestamp(s: &str) -> i64 {
    let parts: Vec<i64> = s
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(6)
        .filter_map(|s| s.parse().ok())
        .collect();
    if parts.len() != 6 {
        return 0;
    }
    let (mut y, m, d) = (parts[0], parts[1], parts[2]);
    y -= i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yo = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146097 + yo * 365 + yo / 4 - yo / 100 + doy - 719468;
    (days * 86400 + parts[3] * 3600 + parts[4] * 60 + parts[5]) * 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_normalization_and_dates() {
        assert_eq!(normalize_query("  BENDS \n Radiohead "), "bends radiohead");
        assert!(timestamp("2026-10-07T01:00:00Z") > timestamp("2026-09-30T23:59:59Z"));
        assert_eq!(timestamp("1970-01-01T00:00:00Z"), 0);
        assert_eq!(timestamp("2000-02-29T00:00:00Z"), 951782400000);
    }
    fn fixture() -> Library {
        let path = std::env::temp_dir().join(format!(
            "spotifolder-library-{}-{}.sqlite",
            std::process::id(),
            rand::random::<u64>()
        ));
        Library::new(
            Db::open(&path).unwrap(),
            Client {
                scheduler: crate::spotify::Scheduler::with_budget(crate::auth::Auth::new(), 0),
            },
        )
    }
    fn playlist(snapshot: &str, owner: &str) -> Value {
        json!({"id":"1234567890123456789012","name":"Bends playlist","owner":{"id":owner},"snapshot_id":snapshot,"items":{"total":0}})
    }
    fn saved(id: &str, added: &str) -> Value {
        json!({"added_at":added,"track":{"id":id,"name":"Black Star","artists":[{"id":"1234567890123456789013","name":"Radiohead"}],"album":{"id":"1234567890123456789014","name":"The Bends"}}})
    }
    #[tokio::test]
    async fn unavailable_search_items_are_excluded_without_panicking() {
        let lib = fixture();
        let playable = saved("1234567890123456789012", "2026-10-07T00:00:00Z")["track"].clone();
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([(
            "/search".into(),
            0,
            Ok(
                json!({"tracks":{"items":[playable,{"id":"1234567890123456789013","is_playable":false},{"id":"1234567890123456789014","type":"episode"}]}}),
            ),
        )]));
        assert_eq!(
            lib.search("Black Star").await.unwrap()["tracks"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[tokio::test]
    async fn unchanged_and_followed_playlists_make_zero_item_calls() {
        let lib = fixture();
        lib.store_playlists(vec![playlist("v1","me"),json!({"id":"1234567890123456789015","name":"Followed","owner":{"id":"other"},"snapshot_id":"v1"})],"me").unwrap();
        lib.db
            .write(|c| {
                c.execute(
                    "UPDATE playlist SET items_snapshot_id=snapshot_id WHERE items_readable=1",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            lib.collection("playlist", "1234567890123456789012")
                .await
                .unwrap()["tracks"],
            json!([])
        );
        assert_eq!(
            lib.collection("playlist", "1234567890123456789015")
                .await
                .unwrap()["header"]["readable"],
            false
        );
        assert_eq!(lib.client.scheduler.calls(), 0);
        lib.store_playlists(vec![playlist("v2", "me")], "me")
            .unwrap();
        let state = lib
            .db
            .read(|c| {
                c.query_row(
                    "SELECT snapshot_id,items_snapshot_id FROM playlist",
                    [],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
            })
            .unwrap();
        assert_eq!(state, ("v2".into(), "v1".into()));
    }
    #[tokio::test]
    async fn saved_reconciliation_preserves_history_and_cached_launch() {
        let lib = fixture();
        let a = "1234567890123456789012";
        let b = "1234567890123456789015";
        lib.db.set("queue", "baseline queue").unwrap();
        lib.store_saved(
            "track",
            vec![
                saved(a, "2026-10-06T00:00:00Z"),
                saved(b, "2026-10-07T00:00:00Z"),
            ],
            false,
        )
        .unwrap();
        assert_eq!(lib.tracks("liked", "").unwrap()[0].id, b);
        lib.db.like(b, true).unwrap();
        assert_eq!(
            lib.db
                .read(
                    |c| c.query_row("SELECT added_at FROM library_item WHERE id=?", [b], |r| r
                        .get::<_, i64>(
                        0
                    ))
                )
                .unwrap(),
            timestamp("2026-10-07T00:00:00Z")
        );
        assert_eq!(
            lib.local_search("BLACK star")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );
        lib.store_saved("track", vec![saved(a, "2026-10-06T00:00:00Z")], true)
            .unwrap();
        assert_eq!(lib.snapshot().unwrap()["liked"], 1);
        assert_eq!(lib.db.setting("queue").unwrap().unwrap(), "baseline queue");
        assert_eq!(lib.client.scheduler.calls(), 0);
    }
    #[tokio::test]
    async fn normalized_search_and_album_cache_are_network_free() {
        let lib = fixture();
        lib.searches
            .lock()
            .unwrap()
            .insert("black star".into(), (now_ms(), json!({"tracks":[]})));
        assert_eq!(
            lib.search("  BLACK   STAR ").await.unwrap(),
            json!({"tracks":[]})
        );
        lib.cache_json("album_tracks:1234567890123456789012", &json!([]))
            .unwrap();
        assert_eq!(
            lib.collection("album", "1234567890123456789012")
                .await
                .unwrap()["tracks"],
            json!([])
        );
        assert_eq!(lib.client.scheduler.calls(), 0);
    }
    #[tokio::test]
    async fn local_search_preserves_unicode_order_limit_and_full_metadata() {
        let lib = fixture();
        let tracks: Vec<_> = (0..15)
            .map(|n| Track {
                id: format!("{n:022}"),
                name: format!("ÉCHO   song {n}"),
                artists: "Björk".into(),
                artist_id: "artist".into(),
                album_id: Some("album".into()),
                album: Some("Album".into()),
                image: Some("https://i.scdn.co/image/fixture".into()),
                duration_ms: 123000,
                isrc: Some(format!("ISRC{n}")),
            })
            .collect();
        lib.db.tracks(tracks).unwrap();
        lib.db
            .write(|c| {
                for n in 0..15 {
                    c.execute(
                        "INSERT INTO library_item VALUES('track',?,?)",
                        params![format!("{n:022}"), n],
                    )?;
                }
                Ok(())
            })
            .unwrap();
        let rows = lib.local_search("  ÉcHo SONG  ").unwrap();
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0]["id"], format!("{:022}", 14));
        assert_eq!(rows[9]["id"], format!("{:022}", 5));
        assert_eq!(rows[0]["track"]["duration_ms"], 123000);
        assert_eq!(rows[0]["track"]["isrc"], "ISRC14");
        assert_eq!(
            lib.local_search("BJÖRK").unwrap().as_array().unwrap().len(),
            10
        );
        assert_eq!(lib.client.scheduler.calls(), 0);
    }
    #[tokio::test]
    async fn paged_playlist_replacement_preserves_duplicate_positions_and_failed_fetch() {
        let lib = fixture();
        let id = "1234567890123456789012";
        lib.store_playlists(vec![playlist("v1", "me")], "me")
            .unwrap();
        let t = saved("1234567890123456789013", "2026-10-07T00:00:00Z")["track"].clone();
        let path = format!("/playlists/{id}/items");
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([
            (
                path.clone(),
                0,
                Ok(json!({"items":[{"item":t}],"total":3,"next":"next"})),
            ),
            (
                path.clone(),
                1,
                Ok(json!({"items":[{"item":null},{"item":t}],"total":3,"next":null})),
            ),
        ]));
        assert_eq!(
            lib.collection("playlist", id).await.unwrap()["tracks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let positions = lib
            .db
            .read(|c| {
                let mut s = c.prepare("SELECT position FROM playlist_item ORDER BY position")?;
                let rows = s.query_map([], |r| r.get::<_, i64>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap();
        assert_eq!(positions, vec![0, 2]);
        lib.store_playlists(vec![playlist("v2", "me")], "me")
            .unwrap();
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([(
            path.clone(),
            0,
            Ok(json!({"items":[],"total":3,"next":"next"})),
        )]));
        assert!(lib.collection("playlist", id).await.is_err());
        assert_eq!(lib.tracks("playlist", id).unwrap().len(), 2);
        assert_eq!(
            lib.db
                .read(
                    |c| c.query_row("SELECT items_snapshot_id FROM playlist", [], |r| r
                        .get::<_, String>(0))
                )
                .unwrap(),
            "v1"
        );
    }
    #[tokio::test]
    async fn saved_boundary_and_daily_removal_reconciliation() {
        let lib = fixture();
        let a = "1234567890123456789012";
        let b = "1234567890123456789015";
        lib.store_saved("track", vec![saved(a, "2026-10-06T00:00:00Z")], true)
            .unwrap();
        lib.cache_json("boundaries:track", &json!({a:"2026-10-06T00:00:00Z"}))
            .unwrap();
        // The known pair ends incremental paging even with a non-null next URL.
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([(
            "/me/tracks".into(),
            0,
            Ok(
                json!({"items":[saved(b,"2026-10-07T00:00:00Z"),saved(a,"2026-10-06T00:00:00Z")],"total":2,"next":"next"}),
            ),
        )]));
        lib.sync_saved("track", "/me/tracks").await.unwrap();
        assert_eq!(lib.snapshot().unwrap()["liked"], 2);
        // A removal changes the count; only a complete reconciliation deletes it.
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([
            (
                "/me/tracks".into(),
                0,
                Ok(json!({"items":[saved(b,"2026-10-07T00:00:00Z")],"total":1,"next":null})),
            ),
            (
                "/me/tracks".into(),
                0,
                Ok(json!({"items":[saved(b,"2026-10-07T00:00:00Z")],"total":1,"next":null})),
            ),
        ]));
        lib.sync_saved("track", "/me/tracks").await.unwrap();
        assert_eq!(lib.snapshot().unwrap()["liked"], 1);
        // A second same-day mismatch defers removal rather than fetching the full list again.
        *lib.responses.lock().unwrap() = Some(std::collections::VecDeque::from([(
            "/me/tracks".into(),
            0,
            Ok(json!({"items":[],"total":0,"next":null})),
        )]));
        lib.sync_saved("track", "/me/tracks").await.unwrap();
        assert_eq!(lib.snapshot().unwrap()["liked"], 1);
    }
}
