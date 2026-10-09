# Spotifolder

Personal Windows Spotify Premium player. PLAN.md defines the full product; docs/history/PHASE1_RESULTS.md, docs/history/PHASE2_RESULTS.md and docs/history/PHASE3_RESULTS.md separate implementation from acceptance evidence.

## Run Spotifolder

Double-click **Start Spotifolder.cmd**, or run `./scripts/app.ps1`. Your saved Spotify login is reused. Startup connects the player without taking over another device.

You can also double-click **Spotifolder.exe** directly in this folder; the command files are optional launchers. Use the title-bar square to maximize, or **F11** to toggle fullscreen. **Escape** leaves fullscreen when no dialog is open; if a dialog is open, close it first. Settings offers the same fullscreen action. **Spotifolder Offline.lnk** opens the executable with `--offline`.

While Spotify is unavailable, close the app and use **Start Spotifolder Offline.cmd** (or `./scripts/app.ps1 -Offline`). This displays your saved library, queue and history without Spotify requests or audio. Close it before restarting normally; a second launch focuses the existing instance. Cached artwork can still load from image URLs. Settings now offers optional media keys and Start with Windows, both off by default. See [PHASE4_6_OFFLINE_RESULTS.md](docs/history/PHASE4_6_OFFLINE_RESULTS.md) for offline implementation, profiling and pending native/listening checks.

Library shows your cached playlists, Liked Songs and saved albums immediately, then syncs in the background. Open a collection and choose Play or Shuffle. Use **Search / Ctrl+K** for tracks, artists, albums and playlists, or **Add links** to paste Spotify links. **Transfer here & play** in link entry starts a new local queue. **Play next** and **Add to end** edit that queue.

Queue supports selecting, playing, removing, clearing and moving upcoming songs. Edits apply at the next track boundary; Play next near the end refreshes the playback window immediately. Shuffle changes the local queue; Repeat cycles Off, All and One. Queue and volume survive restarts; playback begins on your request. History records completed, skipped and stopped sessions locally.

**Add to queue** appears beside songs in collections and search, and in Add links. It adds songs in your chosen order ahead of the remaining playlist/Radio songs, keeps the current track playing and shows a confirmation. Shift+Enter also queues the selected song. Cached local additions need no Spotify request. When using a Spotify context/another device, individual additions go to its active queue and require Spotify access. See docs/history/ADD_TO_QUEUE_RESULTS.md for verification and limitations.

Library, search, collections and artist albums are implemented in Phase 2. Followed playlists offer Spotify context playback and a read-only upcoming queue. On window focus, another active device gets a **Transfer here** banner. Radio v1 supports track/artist seeds, a five-detent Familiar ↔ Adventurous slider and rolling refills. See docs/history/PHASE3_RESULTS.md for Radio/scrollbar verification and pending native/listening acceptance, and docs/history/PHASE2_RESULTS.md for the Library baseline. Phase 0 radio quality and sustained playback gates remain unresolved; the user explicitly authorized Phase 1.

## Keyboard

Space plays/pauses. Ctrl Left/Right skips; Shift Left/Right seeks 10 seconds; Ctrl Up/Down changes volume. Ctrl L/Q/R/N opens Library/Queue/Radio/Now Playing; Ctrl D likes/unlikes; Ctrl K opens search. Type at least two characters; arrows select, Ctrl Tab changes groups, Enter plays/opens, Shift Enter queues a track, and Escape closes. Typing searches your cached library only. Choose **Search Spotify** for online results (or press Enter when there is no selected result). Cooldowns persist across restarts. See docs/history/SEARCH_COOLDOWN_RESULTS.md for the correction and remaining limitations. Radio has current-track/current-artist buttons and a seed-search button. Stop radio cancels generation and leaves audible/queued music in place; preferences apply to the next refill. Radio checks known search cooldowns before activating the player; quota/start failures appear in its status panel. The bottom player status describes current music, not Radio generation. See docs/history/RADIO_START_COOLDOWN_RESULTS.md. Ctrl S toggles shuffle; Ctrl T cycles repeat.

In Library, Collection and Queue, Up/Down, Page Up/Down and Home/End move selection. Slash filters the current list. In local Queue, Enter plays; Shift Enter appends a copy; Delete removes; Alt Up/Down reorders. Escape closes the overlay or clears the filter. Ctrl Shift D shows diagnostics. Ctrl Enter starts radio from a selected track or search artist.

## Build and check

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
npm ci
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run release
./scripts/package.ps1
```

`./scripts/app.ps1 -Dev` starts the native development app. `npm run dev` serves a browser layout preview with a development-only 10,000-row fixture; it cannot play or invoke Rust. The fixture is excluded from production. `cargo run --manifest-path src-tauri/Cargo.toml --bin phase1_check` performs a read-only starter-album check. `cargo run --manifest-path src-tauri/Cargo.toml --bin phase2_check` inspects the cached library without network calls. Add `-- --live` to sync library caches and check search and unchanged-playlist request counts; it never starts playback or changes your Spotify library. For `phase1_check`, adding `-- --local` inspects the local database read-only. Adding `-- --controls` checks the ready Spotifolder device and sets Spotify shuffle off and repeat off without starting playback.

## Configuration and storage

The ignored .env contains the supplied Spotify Client ID, Last.fm key and fixed callback `http://127.0.0.1:8888/callback`; .env.example contains placeholders. Rebuild after changing configuration. Refresh tokens stay in Windows Credential Manager; access tokens stay in memory.

The production DB is `%APPDATA%\spotifolder\spotifolder.sqlite` (WAL, schema 1, single writer and two readers), separate from phase0-radio.sqlite. Diagnostic marks are in `%APPDATA%\spotifolder\logs\perf.jsonl`, with rotation and launch IDs. Like/unlike updates your Spotify library; queue actions control playback.

## Preserved feasibility tests

**Start Phase 0 Playback.cmd** or `./scripts/playback.ps1 -Release` launches the original spike. Radio scripts remain under scripts/. `scripts/phase3-radio-check.ps1` is a bounded live evaluation using an independent cache per seed/detent; respect any Spotify Retry-After before rerunning. `phase3_check --live <track|artist> <id>` checks the production service without playback, sessions or listening events; it writes catalogue/radio caches only. See spikes/phase0-results.md and spikes/phase0-next-steps.md for their evidence and open checks.

Builds, offline tests and browser previews do not verify audible playback, sleep/phone recovery or listener taste quality.

`scripts/package.ps1` publishes the built executable to the workspace root and verifies its hash. A different existing root executable is retained with a timestamp before replacement. `scripts/app.ps1 -Build` builds and publishes it automatically. The standalone executable uses the same AppData cache/login and requires the installed WebView2 runtime; it does not require Node/Rust or a command window to launch. Native maximize/fullscreen visual acceptance is recorded separately in docs/history/PORTABLE_FULLSCREEN_RESULTS.md.

`phase4_check` reads listening history for a supplied cohort JSON file without network calls or enabling v2. `phase6_check` profiles a temporary copy of your database and a separate synthetic 10,000-track cache, with no Spotify requests. `scripts/mem.ps1` samples a running release and its WebView descendants. Exact commands and evidence are in docs/history/PHASE4_6_OFFLINE_RESULTS.md.

