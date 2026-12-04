use rand::SeedableRng;
use serde_json::json;
use spotifolder_core::{
    auth::Auth,
    lastfm::{LastFm, SimilarityProvider},
    radio,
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
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let match_sound = !args.iter().any(|a| a == "--no-sound");
    args.retain(|a| a != "--no-sound");
    let cache = if args.first().map(String::as_str) == Some("--cache") {
        let path = args.get(1).ok_or("Supply a cache path")?.clone();
        args.drain(..2);
        Some(std::path::PathBuf::from(path))
    } else {
        None
    };
    if args.first().map(String::as_str) == Some("--inspect-artist") {
        let artist = args.get(1).ok_or("Supply an artist name")?;
        let auth = Auth::new();
        auth.access_token().await?;
        let spotify = Scheduler::with_budget(auth, 1);
        let value = spotify
            .request(
                spotifolder_core::spotify::Priority::Radio,
                spotifolder_core::spotify::Method::GET,
                "/search",
                vec![
                    ("type".into(), "artist".into()),
                    (
                        "q".into(),
                        format!("artist:\"{}\"", artist.replace('"', " ")),
                    ),
                    ("limit".into(), "5".into()),
                ],
                None,
            )
            .await?;
        for item in value["artists"]["items"].as_array().into_iter().flatten() {
            println!(
                "{}  {}",
                item["id"].as_str().unwrap_or("missing"),
                item["name"].as_str().unwrap_or("missing")
            );
        }
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--check-lastfm") {
        let mut provider = LastFm::new()?;
        let value = provider.similar_tracks("Radiohead", "Karma Police").await?;
        println!(
            "Last.fm reachable: {} candidates; {} network calls; {} cache hits",
            value["similartracks"]["track"]
                .as_array()
                .map_or(0, Vec::len),
            provider.network_calls,
            provider.cache_hits
        );
        return Ok(());
    }
    if args.len() < 2 {
        println!("Usage: radio_cli <artist> <track or -> [adventurousness 0..1] [random-seed]\nAdd --no-sound to skip sound matching (for A/B).\nUse --check-lastfm to verify Last.fm without Spotify login.\nSign in through the playback spike first. Use - for artist radio.");
        return Ok(());
    }
    let a: f64 = args
        .get(2)
        .map(|s| s.parse())
        .transpose()
        .map_err(|_| "Invalid adventurousness")?
        .unwrap_or(0.2);
    if !(0.0..=1.0).contains(&a) {
        return Err("Adventurousness must be 0..1".into());
    }
    let random_seed: u64 = args
        .get(3)
        .map(|s| s.parse())
        .transpose()
        .map_err(|_| "Invalid random seed")?
        .unwrap_or(42);
    let auth = Auth::new();
    auth.access_token().await?;
    let spotify = Scheduler::with_budget(auth, 60);
    let mut provider = if let Some(path) = cache {
        LastFm::at(&path)?
    } else {
        LastFm::new()?
    };
    let mut rng = rand::rngs::StdRng::seed_from_u64(random_seed);
    let started = std::time::Instant::now();
    let title = if args[1] == "-" {
        None
    } else {
        Some(args[1].as_str())
    };
    let mut candidates = radio::generate(&mut provider, &args[0], title, a, &mut rng).await?;
    radio::score(&mut candidates, a);
    let mut sound = std::collections::HashMap::new();
    if match_sound {
        let (adjusted, matches) =
            radio::service::sound_filter(&mut provider, &args[0], title, candidates, &[], a).await;
        candidates = adjusted;
        sound = matches;
    }
    candidates = radio::service::diverse_top(candidates, &args[0], title.is_some());
    let attempted = candidates.len();
    let mut resolved = vec![];
    let mut unresolved = vec![];
    for candidate in &candidates {
        if spotify.calls() >= 60 {
            return Err(
                "Cold-station Spotify request budget reached (60); no further calls made".into(),
            );
        }
        if let Some(track) = radio::resolve(&mut provider, &spotify, candidate).await? {
            resolved.push(track);
        } else {
            unresolved.push(json!({"artist":candidate.artist,"title":candidate.title}));
        }
    }
    let exact = resolved.iter().filter(|t| t.confidence == 1.).count();
    let output = radio::station(resolved, a, &args[0], title.is_some(), &mut rng);
    for (i, t) in output.iter().enumerate() {
        let m = sound
            .get(&radio::normalize::normalize(&t.artist))
            .copied()
            .flatten()
            .map_or("  -".into(), |m| format!("{m:.2}"));
        println!("{:2}. [{m}] {} — {}  {}", i + 1, t.artist, t.title, t.uri);
    }
    let report = json!({"seed":{"artist":args[0],"track":title},"adventurousness":a,"random_seed":random_seed,"attempted":attempted,"exact_resolved":exact,"exact_ratio":exact as f64/attempted.max(1) as f64,"station_size":output.len(),"spotify_calls":spotify.calls(),"lastfm_calls":provider.network_calls,"lastfm_cache_hits":provider.cache_hits,"elapsed_ms":started.elapsed().as_millis(),"tracks":output,"unresolved":unresolved,"listening_rating":null,"resolution_cache_hits":provider.resolution_hits.load(std::sync::atomic::Ordering::Relaxed),"resolution_cache_reads":provider.resolution_reads.load(std::sync::atomic::Ordering::Relaxed),"offline_signals":{"known":0,"unheard":1},"match_sound":match_sound});
    let folder = spotifolder_core::data_dir().join("radio-results");
    std::fs::create_dir_all(&folder).map_err(|_| "Cannot create result folder")?;
    let path = folder.join(format!(
        "phase3-station-{}.json",
        spotifolder_core::lastfm::now_ms()
    ));
    std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap())
        .map_err(|_| "Cannot save station report")?;
    println!("\nExact resolution: {exact}/{attempted}; Spotify calls: {}; elapsed: {} ms\nReport: {}\nUser listening score pending; this is not a Phase 0 pass.",spotify.calls(),started.elapsed().as_millis(),path.display());
    Ok(())
}
