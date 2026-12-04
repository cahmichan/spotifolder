use spotifolder_core::{
    auth::Auth,
    db::Db,
    lastfm::LastFm,
    radio::service::{self, BuildInput},
    spotify::Scheduler,
};
#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
async fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("--live") {
        println!("Use phase3_check --live <track|artist> <Spotify ID> to build two production-service batches without playback. This writes catalogue/radio caches only; it does not create listening sessions or history.");
        return Ok(());
    }
    let kind = args.get(1).ok_or("Supply a seed kind")?;
    let id = args.get(2).ok_or("Supply a seed ID")?;
    let db = Db::open(&spotifolder_core::data_dir().join("spotifolder.sqlite"))?;
    let api = Scheduler::with_budget(Auth::new(), 60);
    let seed = service::seed(&api, kind, id).await?;
    let mut provider = LastFm::production(db.clone())?;
    let mut results = vec![];
    let empty = std::collections::HashSet::new();
    for _ in 0..2 {
        let batch = service::build(
            &mut provider,
            &api,
            &db,
            BuildInput {
                seed: &seed,
                adventurousness: 0.5,
                avoid_recent: true,
                allow_seed_artist: true,
                prefer_liked: true,
                match_sound: true,
                seen: &empty,
                recent: &[],
                session: None,
                steer: &[],
                banned: &empty,
            },
        )
        .await?;
        db.tracks(batch.tracks.clone())?;
        results.push(serde_json::json!({"metrics":batch.metrics,"tracks":batch.tracks,"resolved":batch.resolved}));
    }
    let report = serde_json::json!({"seed":seed,"batches":results,"playback_started":false,"sessions_created":0,"history_written":false});
    let path = std::path::PathBuf::from("evidence/phase3-production-service.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap())
        .map_err(|_| "Cannot save production-service report")?;
    println!(
        "{}",
        serde_json::to_string_pretty(
            &report["batches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| &r["metrics"])
                .collect::<Vec<_>>()
        )
        .unwrap()
    );
    Ok(())
}
