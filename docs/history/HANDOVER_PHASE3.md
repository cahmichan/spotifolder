# Spotifolder handover — Phase 3 radio and Library scrollbar

Prepared 2026-10-07 (Asia/Singapore). Workspace: `C:\Users\admin\Downloads\Spotifolder`.

The user requested a handover for the next chat, including this requirement: “a change in the scroll in the library where it's not a blended colour. It sticks out like a sore thumb. Make it in theme.” This handover records the change for implementation in Phase 3. No Phase 3 implementation or scrollbar edit was made while preparing it.

## Read first

1. This file, then `PHASE2_RESULTS.md` and `evidence/phase2-release.json` for the current baseline and verification.
2. `PLAN.md`, especially §5.3 queue/playback modes, §5.6 radio, §5.7 keyboard, §6 schema, §8 budgets and §9 Phase 3.
3. `ARCHITECTURE_REVIEW.md`, `README.md`, and `PHASE1_RESULTS.md` for architecture and unresolved native acceptance.
4. `spikes/phase0-results.md`, `spikes/phase0-next-steps.md`, `spikes/phase0-radio/seeds.json` and `evaluation-summary.json` for radio failures. Historical statements blocking Phase 1 were superseded by the user's later authorization; their failed quality gates remain evidence.

## Exact starting baseline

- Root Tauri 2 / Rust / SolidJS app. Continue this app; do not substitute the Phase 0 playback spike.
- Release: `src-tauri/target/release/spotifolder.exe`, 16,334,336 bytes.
- SHA-256 rechecked during this handover: `E10D6D3D8BB253E04E610FAF0987648BE44F02571ADA829D773D3CB5B6CDD10F`.
- `evidence/phase2-release.json` contains the final Phase 2 source hashes. Verify them before treating the checkout as that baseline.
- Phase 2 was launched as PID 26576 and reached saved-login SDK ready. That PID was no longer present during handover. Enumerate processes and verify their executable paths before stopping anything; never rely on a historical PID.
- No Git repository exists. Preserve exact Phase 2 frontend/Rust sources and executable in a separately named baseline before substantial edits. Phase 1 copies already exist in `baselines/phase1-20261007/`; do not overwrite them.
- Launch via `Start Spotifolder.cmd` or `scripts/app.ps1`. Native background launches use `Start-Process -WindowStyle Hidden`.
- Credentials are configured in ignored `.env`; refresh token is in Windows Credential Manager. Reuse them without printing secrets or requesting them again. Fixed registered callback: `http://127.0.0.1:8888/callback`.
- Production DB: `%APPDATA%\spotifolder\spotifolder.sqlite`, WAL, schema 1. Preserve library, queue, history and settings. Prototype radio cache is separate: `%APPDATA%\spotifolder\phase0-radio.sqlite`. Do not overwrite production data with spike data.
- Perf logs: `%APPDATA%\spotifolder\logs\perf.jsonl`.

## Phase 2 implemented and verified

Cache-first Library, lazy snapshot-based owned/collaborative playlists, incremental liked-song/saved-album sync, virtualized Collection/Artist views, local-first Ctrl+K search, normalized ten-minute search cache, context playback/read-only external queue, focus takeover detection and Transfer here are implemented. Local queue survives context/remote mode. SDK relinked identity is matched against the playback window. Queue/history source information is preserved.

- 26 Rust tests, production frontend build, core/CLI Clippy, desktop release Clippy and native release build passed.
- Live cache: 19 playlists, 1,720 liked songs, 43 saved albums. First check used 40 calls; warm check used five, with no rate limits. Cached warm snapshot read took 8.0504 ms without preceding network calls. Unchanged playlist, repeated normalized search and throttled focus sync each made zero additional calls.
- Browser fixtures verified virtualized rendering, filtering, keyboard navigation and stale-search protection. They cannot establish native playback acceptance.
- Final native startup sample: shell 1,098.4 ms; cached-library frame 1,236.5 ms; SDK ready 2,941.5 ms, all process-relative. Web API requests at first paint: zero. This sample exceeded the 800 ms cold shell and 1,200 ms cold cache budgets. Repeated cold/warm budgets remain unpassed.

Evidence is under `evidence/phase2-*.json`; see `PHASE2_RESULTS.md` for exact scopes.

## Required Library scrollbar change

Implement this small visual correction as part of Phase 3 before final visual acceptance.

- `src/style.css`: `.library-scroll` currently has only overflow/flex/min-height styling. It receives the default browser scrollbar. `.track-scroll` already specifies `scrollbar-color: #465948 #181f19` and `scrollbar-width: thin`.
- Theme colours currently include body `#121614`, rail `#0e120f`, controls `#222b25`, borders `#334038`, muted green and pale green focus accents. Use this existing dark green palette.
- Give Library a slim, muted green-grey thumb and a track that visually blends into its surrounding dark surface. Avoid a bright default strip, gradients or an unrelated accent. Keep the thumb visible and give hover/drag states a modest increase in contrast. Shared theme tokens/rules with Queue are appropriate; avoid a broad redesign.
- Check standard `scrollbar-color`/`scrollbar-width` plus any necessary Chromium/WebView2 pseudo-element styling. Inspect the actual result in browser and native WebView2; do not infer native appearance from CSS alone.
- Preserve wheel scrolling, thumb drag, Home/End/Page keys, selection, filtering and background-sync scroll retention. Do not hide the scrollbar or change the virtualizer/list geometry to achieve the colour fix.
- Capture before/after visual evidence and verify that the Library scroll track blends with the app while the thumb stays usable. The user's complaint is about the Library; Collection/Artist reuse of the same container should remain consistent.

## Phase 3 scope and sequence

### 1. Reconcile and improve the existing radio engine

The engine already exists in root `src-tauri/src/radio/{mod,candidates,normalize,resolve,score}.rs`, `lastfm.rs`, and `bin/radio_cli.rs`. It is a prototype, not a finished production service. `LastFm` owns a single-threaded `rusqlite::Connection` to `phase0-radio.sqlite`; the provider methods take `&mut self`. Reconcile this with the production DB writer and async desktop state rather than directly sharing that connection across tasks. Preserve the CLI as a bounded regression harness.

Earlier ten-seed tests at adventurousness 0.2 and 0.8: **0/20** stations passed the strict 85% confidence-1.0 requirement; **6/20** produced 25 tracks. Identical normalized names mapped to different Spotify artist IDs, including Not For Radio and The Marías/The Marias. Confidence 0.7 for ambiguity is intentional. Do not relabel ambiguous matches as exact to pass a gate.

Inspect original `%APPDATA%\spotifolder\radio-results\station-*.json` reports and the evaluation summary. Improve identity evidence and diversity before resolution; account for tracks lost to deduplication, sequencing and seed-artist caps. Reconcile any necessary change to the plan's explicit top-30/confidence rules in writing. Missing listener counts also affect scoring. Retain Last.fm as the v1 provider. Shared/warm caches in historical runs do not establish isolated cold-call budgets. Listener ratings and two obscure-seed designations remain pending.

### 2. Production radio sessions and rolling refill

- Use the existing shared Spotify scheduler at P2 Radio priority; never instantiate a second production Spotify budget/rate-limit lane. Last.fm must be throttled to four requests/second and use the planned 30-day similarity/resolution caching.
- Implement Track and Artist seeds, liked/history familiarity signals, v1 scoring, ISRC/title deduplication and sequencing from PLAN §5.6. Phase 4 skip penalties/replay bonuses remain outside this phase.
- Start with 15 tracks. When radio upcoming drops below five, build the next 15 in the background. Maintain the original seed as a 50% anchor; the other half comes from the last three completed radio tracks. Skipped tracks must not become refill seeds. Slider changes apply to the next refill and preserve current/upcoming playback.
- Allow only one refill per session at a time. Use a session generation/cancellation mechanism so stopped/replaced stations cannot append late results. Carry session-wide deduplication and recent sequence context across refills.
- Preserve queue occurrence identity, edited playback windows, existing history end-reason derivation, shuffle/repeat and Phase 2 external/remote transitions. Drop radio on unrelated takeover; do not auto-transfer or play at startup. Make radio stop semantics explicit and preserve the current audible track/upcoming queue according to the chosen documented behavior.
- Persist `radio_session` and associate radio `play_event` rows with it. Existing source=`radio` alone is insufficient for per-session metrics. Integrate with the single production DB writer and normal-exit flush.
- Sparse/unknown seeds need a usable error and offer artist albums where available; network/rate-limit failures need bounded retry/backoff and truthful status without discarding already playable upcoming tracks.

### 3. Radio UI and entry points

- Add Radio view, seed selection from current track/search, Familiar ↔ Adventurous slider with five detents, Avoid recently played (on) and Allow seed artist (on) toggles. Persist the existing planned settings keys.
- Wire Start radio from track selection/current track, artist, and search palette Ctrl+Enter. `src/library.tsx` currently emits “Radio arrives in Phase 3”; replace those placeholders with real actions.
- Add thin `radio_start`, `radio_set_adventurousness`, `radio_stop` commands and `radio_status` idle/building/ready/error events. Coordinate UI status with queue and session lifecycle.
- Extend the debug overlay with per-session early-skip rate, calls per refill and cache-hit rates. Define numerator/denominator from recorded session play events; skipped under 30 seconds is the plan's early-skip rule.
- Update stale Phase 1 diagnostics/help copy in `src/main.tsx` (currently says Library browsing is still to come and Ctrl+K adds music). Keep README and result documentation aligned with actual implemented behavior.

## Code map

- `desktop.rs`: managed state, commands/events, playback modes, queue issue/takeover lifecycle.
- `queue.rs`, `history.rs`: queue occurrences/windows/source and persisted play events. Inspect before integrating refills/session IDs.
- `library.rs`: cached Spotify metadata, liked/history inputs, collections/search and shared scheduler use.
- `db/mod.rs`, `db/migrations.sql`: production writer/readers and existing full v1 schema. Inspect existing radio tables before proposing migrations.
- `spotify/{scheduler,client}.rs`: all Spotify traffic and safe track parsing; preserve unavailable/local/podcast exclusion.
- `src/main.tsx`, `state.ts`, `player/sdk.ts`: shell/navigation/events and SDK state/reconnect.
- `src/library.tsx`, `style.css`: radio selection entry points and scrollbar correction.
- `src/dev-preview.ts`: development-only read-only fixtures, excluded from production; can add radio UI fixtures but cannot claim playback/API acceptance.

## Checks and exit evidence

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo clippy --manifest-path src-tauri/Cargo.toml --features desktop,custom-protocol --bin spotifolder --release -- -D warnings
npm run release
cargo run --manifest-path src-tauri/Cargo.toml --bin phase2_check
```

`phase2_check` defaults to cache-only. `-- --live` makes API reads and updates local library caches; it does not start playback or mutate the Spotify library. `radio_cli` accepts `<artist> <track or -> [adventurousness] [random-seed]`; `-` selects Artist Radio. Inspect its output/budget/cache behavior before running batches. Verify current official Spotify and Last.fm docs when changing API behavior; the plan alone is not live documentation.

Add meaningful radio tests for identity confidence, normalization, duplicate/session exclusion, scoring/sequencing, refill concurrency/cancellation, completed-versus-skipped seed selection, session history and failure preservation. Re-run the same ten seeds with bounded calls and report identity rate, station size, duplicate keys, elapsed time and independent cold versus warm cache results. Radio targets include ≤60 Spotify calls/≤8 seconds cold; warm similarity cache hit ≥70% and resolution hit ≥50%.

Phase 3 listening exit requires **10 real sessions**, measured early-skip rate (target <25%, or written decision accepting the measurement), and queue refill that maintains ≥5 upcoming while active, network permitting. The plan triggers refill below five, so measure the actual low-water behavior and latency; do not claim the stronger ≥5 gate from merely implementing the trigger. Collect listening evidence instead of fabricating sessions from fixtures.

## Native acceptance carried forward

Owned playlist/album/Liked Songs audible playback; native shortcuts and queue insertion; followed-playlist context/read-only queue; phone takeover/transfer/relinked tracks; sustained playback, sleep/network recovery; normal-exit history flush and restart restore; repeated cold/warm startup and real-list frame timings remain open. The forced shutdown of the old Phase 1 process did not verify history flushing. SDK ready, builds, CLI checks and browser fixtures are separate evidence from audible/native acceptance.

Implement Phase 3 and the scrollbar correction, then write `PHASE3_RESULTS.md` with exact executable hash/source receipt, offline/live/browser results and remaining native/listening gates. Do not declare all phases accepted when these checks remain open.

## Paste into the next chat

> Continue Spotifolder Phase 3 in `C:\Users\admin\Downloads\Spotifolder`. Read `HANDOVER_PHASE3.md` first, then implement Radio v1 and the Library scrollbar theme correction. Preserve the exact Phase 2 baseline and existing user data, reconcile the earlier radio quality failures, and keep offline checks separate from real listening/native acceptance.
