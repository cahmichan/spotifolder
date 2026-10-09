use spotifolder_core::radio::evaluation::{compare, SessionRate};
#[derive(serde::Deserialize)]
struct Cohorts {
    v1: Vec<i64>,
    v2: Vec<i64>,
}
fn main() -> Result<(), String> {
    let Some(path) = std::env::args().nth(1) else {
        println!("Supply a local cohort JSON file with v1 and v2 session ID arrays. This tool only reads history; it never enables v2 or requests Spotify.");
        return Ok(());
    };
    let cohorts: Cohorts =
        serde_json::from_slice(&std::fs::read(path).map_err(|_| "Cannot read cohort file")?)
            .map_err(|_| "Invalid cohort JSON")?;
    let c = rusqlite::Connection::open_with_flags(
        spotifolder_core::data_dir().join("spotifolder.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| "Cannot read listening history")?;
    let read = |ids: Vec<i64>| -> Result<Vec<SessionRate>, String> {
        ids.into_iter().map(|id| {
        let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM radio_session WHERE id=?)",[id],|r|r.get(0)).map_err(|_|"Cannot check session")?;
        if !exists {return Err(format!("Unknown listening session {id}"));}
        c.query_row("SELECT COUNT(*),COALESCE(SUM(end_reason='skipped' AND played_ms<30000),0) FROM play_event WHERE radio_session_id=? AND end_reason IN ('completed','skipped')",[id],|r|Ok(SessionRate{id,ended:r.get(0)?,early:r.get(1)?})).map_err(|_|"Cannot read session plays".into())
    }).collect()
    };
    let report = compare(&read(cohorts.v1)?, &read(cohorts.v2)?)?;
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}
