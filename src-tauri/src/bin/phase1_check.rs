use spotifolder_core::{
    auth::Auth,
    spotify::{client::Client, Scheduler},
};
#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--local") {
        let path = spotifolder_core::data_dir().join("spotifolder.sqlite");
        let db =
            rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .expect("Open the main app first");
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        let mode: String = db
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        let mut statement = db
            .prepare(
                "SELECT end_reason,COUNT(*),SUM(played_ms) FROM play_event GROUP BY end_reason",
            )
            .unwrap();
        let events:Vec<_>=statement.query_map([],|r|Ok(serde_json::json!({"reason":r.get::<_,String>(0)?,"count":r.get::<_,i64>(1)?,"played_ms":r.get::<_,i64>(2)?}))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        let queue: Option<String> = db
            .query_row("SELECT value FROM setting WHERE key='queue'", [], |r| {
                r.get(0)
            })
            .ok();
        println!(
            "{}",
            serde_json::json!({"schema":version,"journal_mode":mode,"history":events,"queue_saved":queue.is_some(),"queued_upcoming":queue.and_then(|v|serde_json::from_str::<spotifolder_core::queue::Queue>(&v).ok()).map(|q|q.upcoming.len())})
        );
        return;
    }
    let client = Client {
        scheduler: Scheduler::with_budget(Auth::new(), 5),
    };
    if std::env::args().any(|a| a == "--controls") {
        let result = async {
            use spotifolder_core::spotify::{Method, Priority};
            let devices = client
                .scheduler
                .request(
                    Priority::Interactive,
                    Method::GET,
                    "/me/player/devices",
                    vec![],
                    None,
                )
                .await?;
            let device = devices["devices"]
                .as_array()
                .and_then(|a| a.iter().find(|d| d["name"] == "Spotifolder"))
                .and_then(|d| d["id"].as_str())
                .ok_or("Spotifolder device not found; open the app first")?;
            for (endpoint, value) in [
                ("/me/player/shuffle", "false"),
                ("/me/player/repeat", "off"),
            ] {
                client
                    .scheduler
                    .request(
                        Priority::Interactive,
                        Method::PUT,
                        endpoint,
                        vec![
                            ("device_id".into(), device.into()),
                            ("state".into(), value.into()),
                        ],
                        None,
                    )
                    .await?;
            }
            let state = client
                .scheduler
                .request(
                    Priority::Interactive,
                    Method::GET,
                    "/me/player",
                    vec![],
                    None,
                )
                .await?;
            if state["shuffle_state"] != false || state["repeat_state"] != "off" {
                return Err(
                    "Spotify accepted controls but their state is not yet confirmed".into(),
                );
            }
            Ok::<_, String>(())
        }
        .await;
        match result {
            Ok(()) => println!(
                "{}",
                serde_json::json!({"controls_ok":true,"calls":client.scheduler.calls(),"play_started":false})
            ),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    match client.album("35UJLpClj5EDrhpNIi4DFg").await {
        Ok(tracks) => {
            let saved_check = client.liked(&tracks[0].id).await;
            let saved_endpoint_ok = saved_check.is_ok();
            let output = serde_json::json!({"album":tracks[0].album,"artist":tracks[0].artists,"tracks":tracks.len(),"api_calls":client.scheduler.calls(),"library_contains_ok":saved_endpoint_ok,"library_error":saved_check.err(),"ids_valid":tracks.iter().all(|t|spotifolder_core::queue::valid_id(&t.id)),"metadata":tracks});
            let path = spotifolder_core::data_dir().join("phase1-album-check.json");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serde_json::to_string_pretty(&output).unwrap()).unwrap();
            println!(
                "{}",
                serde_json::json!({"album":output["album"],"artist":output["artist"],"tracks":output["tracks"],"api_calls":output["api_calls"],"library_contains_ok":saved_endpoint_ok,"result":path})
            );
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
