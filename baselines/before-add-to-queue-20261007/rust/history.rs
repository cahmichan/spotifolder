use crate::{db::Db, queue::Track};
use rusqlite::params;
use std::time::Instant;
pub struct Recorder {
    open: Option<Event>,
    skip: bool,
    source: String,
    session: Option<i64>,
}
struct Event {
    track: Track,
    source: String,
    session: Option<i64>,
    started: i64,
    played: u64,
    last: Instant,
    position: u64,
    paused: bool,
    paused_since: Option<Instant>,
}
pub fn reason(position: u64, duration: u64, skip: bool) -> &'static str {
    if !skip
        && duration > 0
        && (position >= duration.saturating_sub(5000) || position as f64 >= duration as f64 * 0.95)
    {
        "completed"
    } else {
        "skipped"
    }
}
impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}
impl Recorder {
    pub fn new() -> Self {
        Self {
            open: None,
            skip: false,
            source: "local".into(),
            session: None,
        }
    }
    pub fn set_source(&mut self, source: &str) {
        self.source = source.to_string();
    }
    pub fn set_session(&mut self, session: Option<i64>) {
        self.session = session;
    }
    pub fn skip(&mut self) {
        self.skip = true;
    }
    pub fn observe(
        &mut self,
        db: &Db,
        track: Track,
        position: u64,
        paused: bool,
        rollover: bool,
    ) -> Result<(), String> {
        let now = Instant::now();
        if let Some(e) = &mut self.open {
            if !e.paused {
                let elapsed = now.duration_since(e.last).as_millis() as u64;
                e.played += elapsed;
                e.position = e.position.saturating_add(elapsed).min(e.track.duration_ms);
            }
            e.last = now;
        }
        if self
            .open
            .as_ref()
            .is_some_and(|e| e.track.id != track.id || rollover)
        {
            let e = self.open.as_ref().unwrap();
            let projected = e.position;
            let why = reason(projected, e.track.duration_ms, self.skip);
            self.close(db, why)?;
            self.skip = false;
        }
        if self.open.is_none() && !paused {
            self.open = Some(Event {
                track,
                source: self.source.clone(),
                session: self.session,
                started: crate::lastfm::now_ms(),
                played: 0,
                last: now,
                position,
                paused,
                paused_since: None,
            });
        }
        if let Some(e) = &mut self.open {
            e.position = position;
            if paused && !e.paused {
                e.paused_since = Some(now);
            }
            if !paused {
                e.paused_since = None;
            }
            e.paused = paused;
        }
        Ok(())
    }
    pub fn idle(&mut self, db: &Db) -> Result<(), String> {
        if self
            .open
            .as_ref()
            .and_then(|e| e.paused_since)
            .is_some_and(|t| t.elapsed().as_secs() >= 1800)
        {
            self.close(db, "stopped")?;
        }
        Ok(())
    }
    pub fn close(&mut self, db: &Db, why: &'static str) -> Result<(), String> {
        self.skip = false;
        if let Some(mut e) = self.open.take() {
            if !e.paused {
                e.played += e.last.elapsed().as_millis() as u64;
            }
            db.write(move|c|{c.execute("INSERT INTO play_event(track_id,artist_id,started_at,played_ms,duration_ms,end_reason,source,radio_session_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![e.track.id,e.track.artist_id,e.started,e.played,e.track.duration_ms,why,e.source,e.session])?;Ok(())})?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_and_explicit_skip() {
        assert_eq!(reason(190000, 200000, false), "completed");
        assert_eq!(reason(196000, 200000, true), "skipped");
        assert_eq!(reason(12000, 200000, false), "skipped");
        assert_eq!(reason(0, 0, false), "skipped");
    }
    #[test]
    fn transitions_write_real_sql_rows_and_quit_flushes() {
        let path = std::env::temp_dir().join(format!(
            "spotifolder-history-test-{}.sqlite",
            rand::random::<u64>()
        ));
        let db = Db::open(&path).unwrap();
        let mut recorder = Recorder::new();
        let track = Track {
            id: "0000000000000000000001".into(),
            artist_id: "artist".into(),
            duration_ms: 200000,
            ..Track::default()
        };
        let session = db
            .write(|c| {
                c.execute(
                    "INSERT INTO radio_session VALUES(1,'track','seed',0.5,0)",
                    [],
                )?;
                Ok(1)
            })
            .unwrap();
        recorder.set_session(Some(session));
        recorder.set_source("album");
        recorder
            .observe(&db, track.clone(), 196000, false, false)
            .unwrap();
        let mut next = track.clone();
        next.id = "0000000000000000000002".into();
        recorder.set_session(None);
        recorder.set_source("external");
        recorder
            .observe(&db, next.clone(), 0, false, false)
            .unwrap();
        recorder.skip();
        recorder
            .observe(&db, track.clone(), 0, false, false)
            .unwrap();
        recorder.close(&db, "stopped").unwrap();
        let rows = db
            .read(|c| {
                let mut st =
                    c.prepare("SELECT track_id,end_reason,source FROM play_event ORDER BY id")?;
                let mapped = st.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap();
        assert_eq!(
            rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
            vec!["completed", "skipped", "stopped"]
        );
        assert_eq!(rows[0].0, track.id);
        assert_eq!(
            rows.iter().map(|r| r.2.as_str()).collect::<Vec<_>>(),
            vec!["album", "external", "external"]
        );
        let sessions = db
            .read(|c| {
                let mut st = c.prepare("SELECT radio_session_id FROM play_event ORDER BY id")?;
                let rows = st.query_map([], |r| r.get::<_, Option<i64>>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap();
        assert_eq!(sessions, vec![Some(1), None, None]);
        drop(db); // Writer owns its connection until the channel closes; cleanup is best effort on Windows.
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
