use crate::queue::Track;
use rusqlite::{params, Connection};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc, Arc, Mutex,
};
type Job = Box<dyn FnOnce(&mut Connection) + Send>;
#[derive(Clone)]
pub struct Db {
    writer: mpsc::Sender<Job>,
    reads: Arc<[Mutex<Connection>; 2]>,
    next: Arc<AtomicUsize>,
}
fn configure(c: &Connection) -> Result<(), String> {
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| "Database busy timeout failed")?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")
        .map_err(|_| "Database configuration failed".into())
}
pub fn migrate(c: &mut Connection) -> Result<(), String> {
    configure(c)?;
    let version: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| "Cannot read schema version")?;
    if version > 1 {
        return Err("Database belongs to a newer app version".into());
    }
    if version == 0 {
        let tx = c
            .transaction()
            .map_err(|_| "Cannot start schema migration")?;
        tx.execute_batch(include_str!("migrations.sql"))
            .map_err(|_| "Schema migration failed")?;
        tx.pragma_update(None, "user_version", 1)
            .map_err(|_| "Cannot save schema version")?;
        tx.commit().map_err(|_| "Cannot commit schema migration")?;
    }
    Ok(())
}
impl Db {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| "Cannot create database folder")?;
        }
        let mut c = Connection::open(path).map_err(|_| "Cannot open database")?;
        migrate(&mut c)?;
        let one = Connection::open(path).map_err(|_| "Cannot open database reader")?;
        configure(&one)?;
        let two = Connection::open(path).map_err(|_| "Cannot open database reader")?;
        configure(&two)?;
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("spotifolder-db".into())
            .spawn(move || {
                for job in rx {
                    job(&mut c);
                }
            })
            .map_err(|_| "Cannot start database writer")?;
        Ok(Self {
            writer: tx,
            reads: Arc::new([Mutex::new(one), Mutex::new(two)]),
            next: Arc::new(AtomicUsize::new(0)),
        })
    }
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let i = self.next.fetch_add(1, Ordering::Relaxed) % 2;
        let c = self.reads[i]
            .lock()
            .map_err(|_| "Database reader unavailable")?;
        f(&c).map_err(|_| "Database read failed".into())
    }
    pub fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.writer
            .send(Box::new(move |c| {
                let _ = tx.send(f(c).map_err(|_| "Database write failed".to_string()));
            }))
            .map_err(|_| "Database writer unavailable")?;
        rx.recv().map_err(|_| "Database writer stopped")?
    }
    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        self.read(|c| {
            use rusqlite::OptionalExtension;
            c.query_row("SELECT value FROM setting WHERE key=?", [key], |r| r.get(0))
                .optional()
        })
    }
    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let key = key.to_string();
        let value = value.to_string();
        self.write(move|c|{c.execute("INSERT INTO setting VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value])?;Ok(())})
    }
    pub fn unset(&self, key: &str) -> Result<(), String> {
        let key = key.to_string();
        self.write(move |c| {
            c.execute("DELETE FROM setting WHERE key=?", [key])?;
            Ok(())
        })
    }
    pub fn tracks(&self, tracks: Vec<Track>) -> Result<(), String> {
        self.write(move|c|{let tx=c.transaction()?;for t in tracks {tx.execute("INSERT INTO track VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(id) DO UPDATE SET name=excluded.name,norm_title=excluded.norm_title,artists_display=excluded.artists_display,primary_artist_id=excluded.primary_artist_id,album_id=excluded.album_id,album_name=excluded.album_name,image_url=excluded.image_url,duration_ms=excluded.duration_ms,isrc=excluded.isrc,fetched_at=excluded.fetched_at",params![t.id,t.name,crate::radio::normalize::normalize(&t.name),t.artists,t.artist_id,t.album_id,t.album,t.image,t.duration_ms,t.isrc,crate::lastfm::now_ms()])?;}tx.commit()})
    }
    pub fn track(&self, id: &str) -> Result<Option<Track>, String> {
        self.read(|c| {
            use rusqlite::OptionalExtension;
            c.query_row("SELECT id,name,artists_display,primary_artist_id,album_id,album_name,image_url,duration_ms,isrc FROM track WHERE id=?", [id], |r| {
                Ok(Track {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    artists: r.get(2)?,
                    artist_id: r.get(3)?,
                    album_id: r.get(4)?,
                    album: r.get(5)?,
                    image: r.get(6)?,
                    duration_ms: r.get::<_, Option<u64>>(7)?.unwrap_or(0),
                    isrc: r.get(8)?,
                })
            })
            .optional()
        })
    }
    pub fn liked(&self, id: &str) -> Result<bool, String> {
        self.read(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM library_item WHERE kind='track' AND id=?)",
                [id],
                |r| r.get(0),
            )
        })
    }
    pub fn like(&self, id: &str, liked: bool) -> Result<(), String> {
        let id = id.to_string();
        self.write(move |c| {
            if liked {
                c.execute(
                    "INSERT OR IGNORE INTO library_item VALUES('track',?1,?2)",
                    params![id, crate::lastfm::now_ms()],
                )?;
            } else {
                c.execute("DELETE FROM library_item WHERE kind='track' AND id=?", [id])?;
            }
            Ok(())
        })
    }
    pub fn housekeeping(&self) -> Result<(), String> {
        let now = crate::lastfm::now_ms();
        let last = self
            .setting("last_housekeeping")?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        if now - last < 86400000 {
            return Ok(());
        }
        self.write(move |c| {
            c.execute(
                "DELETE FROM similarity_cache WHERE fetched_at<?",
                [now - 90 * 86400000],
            )?;
            c.execute(
                "DELETE FROM resolution WHERE spotify_id IS NULL AND resolved_at<?",
                [now - 30 * 86400000],
            )?;
            c.execute_batch("PRAGMA optimize")?;
            Ok(())
        })?;
        self.set("last_housekeeping", &now.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schema_atomic_and_idempotent() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c).unwrap();
        migrate(&mut c).unwrap();
        let count: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 12);
        assert!(c
            .execute("INSERT INTO library_item VALUES('bad','x',0)", [])
            .is_err());
        assert!(c
            .execute(
                "INSERT INTO playlist_item VALUES('missing',0,'track',0)",
                []
            )
            .is_err());
    }
}
