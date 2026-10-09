//! Cache-only profiling on a transactionally consistent COPY. Never authenticates or syncs.
use serde_json::{json, Value};
use spotifolder_core::{
    auth::Auth,
    db::Db,
    library::Library,
    spotify::{client::Client, Scheduler},
};
use std::time::Instant;
fn timings(mut work: impl FnMut() -> Result<Value, String>) -> Result<Value, String> {
    let mut ms = Vec::new();
    let mut bytes = 0;
    for _ in 0..50 {
        let start = Instant::now();
        let value = work()?;
        ms.push(start.elapsed().as_secs_f64() * 1000.);
        bytes = serde_json::to_vec(&value)
            .map_err(|_| "Cannot serialize profile")?
            .len();
    }
    ms.sort_by(f64::total_cmp);
    Ok(json!({"samples":50,"p50_ms":ms[24],"p95_ms":ms[47],"max_ms":ms[49],"payload_bytes":bytes}))
}
fn profile(db: Db) -> Result<Value, String> {
    let client = Client {
        scheduler: Scheduler::with_budget(Auth::new(), 0),
    };
    let library = Library::new(db.clone(), client.clone());
    let counts=db.read(|c|c.query_row("SELECT (SELECT COUNT(*) FROM track),(SELECT COUNT(*) FROM library_item WHERE kind='track'),(SELECT COUNT(*) FROM playlist),(SELECT COUNT(*) FROM radio_session),(SELECT COUNT(*) FROM play_event)",[],|r|Ok(json!({"tracks":r.get::<_,i64>(0)?,"liked":r.get::<_,i64>(1)?,"playlists":r.get::<_,i64>(2)?,"radio_sessions":r.get::<_,i64>(3)?,"play_events":r.get::<_,i64>(4)?}))))?;
    let snapshot = timings(|| library.snapshot())?;
    let collection = timings(|| library.cached_collection("liked", "liked"))?;
    let search = timings(|| library.local_search("radio"))?;
    let queue = db.setting("queue")?.map(|v| v.len()).unwrap_or(0);
    let plans=db.read(|c| {let mut s=c.prepare("EXPLAIN QUERY PLAN SELECT t.* FROM track t JOIN library_item l ON l.kind='track' AND t.id=l.id ORDER BY l.added_at DESC")?;let rows=s.query_map([],|r|r.get::<_,String>(3))?;rows.collect::<rusqlite::Result<Vec<_>>>()})?;
    Ok(
        json!({"counts":counts,"snapshot":snapshot,"liked_collection":collection,"local_search":search,"saved_queue_bytes":queue,"liked_query_plan":plans,"spotify_calls":client.scheduler.calls(),"scope":"copied cache; excludes native startup, SDK and playback"}),
    )
}
#[tokio::main]
async fn main() -> Result<(), String> {
    let folder = std::env::temp_dir().join(format!(
        "spotifolder-profile-{}-{}",
        std::process::id(),
        spotifolder_core::lastfm::now_ms()
    ));
    std::fs::create_dir(&folder).map_err(|_| "Cannot create profile folder")?;
    let result = (|| {
        let path = folder.join("cache.sqlite");
        let source = rusqlite::Connection::open_with_flags(
            spotifolder_core::data_dir().join("spotifolder.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| "Cannot read existing cache")?;
        source
            .backup(rusqlite::DatabaseName::Main, &path, None)
            .map_err(|_| "Cannot snapshot cache")?;
        let real = profile(Db::open(&path)?)?;
        let synthetic = Db::open(&folder.join("fixture.sqlite"))?;
        synthetic.write(|c| {let tx=c.transaction()?;for n in 0..10000 {let id=format!("{n:022}");tx.execute("INSERT INTO track VALUES(?1,?2,?3,'Fixture Artist','fixture-artist',NULL,NULL,NULL,180000,NULL,0)",rusqlite::params![id,format!("Fixture track {n}"),format!("fixture track {n}")])?;tx.execute("INSERT INTO library_item VALUES('track',?1,?2)",rusqlite::params![id,n])?;}tx.commit()})?;
        let fixture = profile(synthetic)?;
        println!("{}",serde_json::to_string_pretty(&json!({"real_cache":real,"synthetic_10000":fixture,"production_database":"read-only source; all work uses a temporary copy"})).unwrap());
        Ok::<_, String>(())
    })();
    // Only files created in this unique folder are removed, without recursive deletion.
    for name in [
        "cache.sqlite",
        "cache.sqlite-wal",
        "cache.sqlite-shm",
        "fixture.sqlite",
        "fixture.sqlite-wal",
        "fixture.sqlite-shm",
    ] {
        let _ = std::fs::remove_file(folder.join(name));
    }
    let _ = std::fs::remove_dir(&folder);
    result
}
