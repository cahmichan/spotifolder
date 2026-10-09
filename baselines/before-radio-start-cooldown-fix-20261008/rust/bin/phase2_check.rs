use spotifolder_core::{
    auth::Auth,
    db::Db,
    library::Library,
    spotify::{client::Client, Scheduler},
};
#[tokio::main]
async fn main() -> Result<(), String> {
    let client = Client {
        scheduler: Scheduler::with_budget(Auth::new(), 250),
    };
    let library = Library::new(
        Db::open(&spotifolder_core::data_dir().join("spotifolder.sqlite"))?,
        client.clone(),
    );
    let start = std::time::Instant::now();
    let cached = library.snapshot()?;
    let mut report = serde_json::json!({"cached_snapshot_ms":start.elapsed().as_secs_f64()*1000.0,"before_network_calls":client.scheduler.calls(),"cached_playlists":cached["playlists"].as_array().map(Vec::len),"cached_albums":cached["albums"].as_array().map(Vec::len),"cached_liked":cached["liked"]});
    if std::env::args().any(|a| a == "--live") {
        library.sync().await?;
        let snapshot = library.snapshot()?;
        report["synced_playlists"] =
            serde_json::json!(snapshot["playlists"].as_array().map(Vec::len));
        report["synced_albums"] = serde_json::json!(snapshot["albums"].as_array().map(Vec::len));
        report["synced_liked"] = snapshot["liked"].clone();
        if let Some(p) = snapshot["playlists"]
            .as_array()
            .and_then(|p| p.iter().find(|p| p["readable"] == true))
        {
            let id = p["id"].as_str().unwrap();
            let collection = library.collection("playlist", id).await?;
            let before = client.scheduler.calls();
            library.collection("playlist", id).await?;
            report["unchanged_playlist_item_calls"] =
                serde_json::json!(client.scheduler.calls() - before);
            report["playlist_tracks"] =
                serde_json::json!(collection["tracks"].as_array().map(Vec::len));
        }
        let search = library.search("Radiohead").await?;
        let before = client.scheduler.calls();
        library.search("  RADIOHEAD ").await?;
        report["normalized_search_cache_calls"] =
            serde_json::json!(client.scheduler.calls() - before);
        report["search_group_sizes"] = serde_json::json!({"tracks":search["tracks"].as_array().map(Vec::len),"artists":search["artists"].as_array().map(Vec::len),"albums":search["albums"].as_array().map(Vec::len),"playlists":search["playlists"].as_array().map(Vec::len)});
        let before = client.scheduler.calls();
        library.sync().await?;
        report["throttled_focus_calls"] = serde_json::json!(client.scheduler.calls() - before);
    }
    report["requests"] = client.scheduler.diagnostics();
    report["caches"] = library.diagnostics();
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    std::fs::write(
        spotifolder_core::data_dir().join("phase2-check.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .map_err(|_| "Cannot save Phase 2 receipt".to_string())?;
    Ok(())
}
