> Continuation update, 2026-10-07: Phase 2 implementation is now in the root app. Read `PHASE2_RESULTS.md` for the current candidate, evidence and remaining native acceptance. The original pre-implementation handover below is preserved as history.

# Spotifolder handover — start Phase 2

Prepared 2026-10-07 (Asia/Singapore). Workspace: `C:\Users\admin\Downloads\Spotifolder`. User requested a handover to start Phase 2 in another chat. No Phase 2 implementation was started in this chat.

## Read first

1. `PLAN.md`: product contract, §5.3 playback modes, §5.4 sync, §5.5 search, §5.7 keyboard, §6 schema, §8 budgets, Phase 2 gates.
2. `PHASE1_RESULTS.md`: current implementation, exact candidate, offline versus live evidence and open acceptance.
3. `ARCHITECTURE_REVIEW.md`, then `README.md`.
4. `spikes/phase0-results.md` and `spikes/phase0-next-steps.md` for historical feasibility and unresolved gates. The root app is the current implementation; do not substitute the old playback spike.

## Current baseline

- Root Tauri 2 / Rust / SolidJS app. Launch with `Start Spotifolder.cmd` or `scripts/app.ps1`; old spike remains available through `Start Phase 0 Playback.cmd`.
- Release: `src-tauri/target/release/spotifolder.exe`, 15,609,344 bytes.
- Verified SHA-256 at handover: `E2CF60CDF10F211B7FA3E8478BA7A4EB9DD75EEE687DC982A8275B93DE1D8EBA`.
- Process 20120 is running from the root release at handover. Recheck before stopping/replacing; stop normally when possible so open history is flushed.
- Credentials/configuration already exist in ignored `.env`; do not request the keys again or expose them. Refresh token is in Windows Credential Manager. Fixed registered redirect: `http://127.0.0.1:8888/callback`. Node/npm, Rust stable MSVC, build tools, Windows SDK and WebView2 are installed.
- Production DB: `%APPDATA%\spotifolder\spotifolder.sqlite`, schema 1, WAL, all 12 planned tables. Phase 0 DB is separate. Preserve user data. Logs: `%APPDATA%\spotifolder\logs\perf.jsonl`.
- No Git repository was present; do not assume Git history or a clean checkout. Preserve the baseline before substantial Phase 2 edits.

## Phase 1 status and most recent failure

Core playback shell, local editable queue, shuffle/repeat, history recording, login, settings, shortcuts and diagnostics are implemented. Library currently offers a starter album and Spotify link entry. Full Library/Search/Artist/Collection and radio destinations are not implemented.

The user had verified audio, two-song next/previous, seeking, volume and advancing/pausing progress in the **old Phase 0 spike**. These confirmations do not pass the root Phase 1 app.

First root candidate failed the user's “Play The Bends” test with HTTP 411. Reconnecting then stayed at “Complete sign in in your browser…”. Repairs in the current candidate:

- `spotify/scheduler.rs`: empty PUT/POST/DELETE requests send Content-Length: 0. Known successful void controls accept non-JSON bodies (Spotify returned HTTP 200 with 27 non-JSON bytes). GET responses still require valid JSON. Errors include endpoint and status.
- `auth.rs`: valid cached tokens are available before taking the browser-login flow lock; pending login can be cancelled through Notify. Cancellation future is created before listener/browser opening.
- `desktop.rs` and `src/main.tsx`: cancel-login command and visible Cancel sign in button; failed/cancelled login restores a usable status.

Verified: all **19 Rust library tests pass**, including wire headers, void-response decoding, cached token access while login holds the flow mutex, real isolated SQL history rows and queue boundaries/duplicates/order. Core/CLI and native release Clippy pass with warnings denied; TypeScript/Vite and native release build pass. Live Spotify control check passed four calls: find Spotifolder, set shuffle false/repeat off, verify player state. It did **not** start audio.

Corrected root reached SDK ready on saved login: first paint 622.5 ms, interactive 622.8 ms, SDK ready 2,273.9 ms (one sample). First candidate SDK startup was 3,226.4 ms. Repeated cold/warm budgets are unpassed.

**Pending user question, with no answer yet:** In corrected root, wait for Player ready and click Play The Bends without signing in again. Confirm audio, moving progress and 11 upcoming songs (album has 12). Do not claim this passed. Queue editing across audible boundaries, natural-end/skip/quit production history, normal restart restore, sleep/network/phone recovery and native shortcut acceptance also remain open; see PHASE1_RESULTS.md. Phase 0 sustained playback/radio quality gates remain open. User explicitly authorized Phase 1 despite those gates; do not relabel them passed or silently block Phase 2 work on them.

## Phase 2 scope

Implement the plan's Library and Search phase, preserving the working playback foundation:

1. Cache-first library snapshot and background P3 sync for all playlist pages, liked songs and saved albums. Render cached rows before sync; update in place without scroll reset. Focus sync is throttled to at least 10 minutes apart.
2. Playlist item reads are lazy, owned/collaborative only, and snapshot based. Unchanged playlist snapshots must produce zero item requests. Replace fetched rows atomically. Followed/unreadable playlists need their separate play-only behavior.
3. Incremental newest-first liked-song/album sync uses known `(id, added_at)` boundaries; count mismatch schedules full reconciliation no more than once per day. Cache metadata whenever encountered; no unnecessary per-item calls.
4. Library, Collection (owned and followed variants), and Artist views with bounded/virtualized rows and appropriate artwork sizes.
5. Ctrl+K search palette: immediate local results, 120 ms debounce, minimum two characters, stale result cancellation, one multi-type search call with limit 10/type, normalized-query 10-minute in-memory cache. Groups Tracks/Artists/Albums/Playlists, arrows and Tab; Enter plays/opens, Shift+Enter queues tracks, Escape closes. Ctrl+Enter radio remains Phase 3; don't claim radio is available.
6. External mode: context playback for unreadable playlists; read-only upcoming from GET /me/player/queue once when Queue opens. Remote mode: detect another active device on focus and offer Transfer here. Handle takeover/linked_from identity without corrupting the local queue or hijacking playback at startup.
7. Add cache-hit diagnostics with the new caches; preserve scheduler priorities, shared rate-limit handling and bounded API usage.

Phase 2 gates: real-library launch budgets, second launch renders cache with zero network calls before first paint, unchanged playlists cause zero item calls, applicable keyboard map works. Use current official Spotify docs to verify development-mode endpoints/response shapes/scopes; the plan is not proof of current API behavior. Radio engine promotion, continuous radio refill, slider and taste testing belong to Phase 3.

## Code map

- `src-tauri/src/desktop.rs`: Tauri state, commands/events, queue orchestration, lifecycle.
- `src-tauri/src/auth.rs`: PKCE, keyring, token refresh/cancel.
- `src-tauri/src/spotify/{scheduler,client}.rs`: prioritized API transport and high-level operations. All Web API requests must use the shared scheduler.
- `src-tauri/src/db/{mod.rs,migrations.sql}`: writer/readers/schema/settings and track/liked persistence.
- `src-tauri/src/queue.rs`, `history.rs`, `perf.rs`: occurrence-aware local queue, listening recorder, rotated diagnostics.
- `src/main.tsx`, `src/state.ts`, `src/player/sdk.ts`: views/signals/RPC and SDK lifecycle/progress. Queue TrackList virtualizer is mounted inside Queue view; keep this lifecycle to avoid the previous zero-row rendering bug.
- `src/dev-preview.ts`: development-only 10,000-row browser layout fixture, excluded from production. Browser preview cannot invoke Rust or establish playback acceptance.
- `src-tauri/src/bin/phase1_check.rs`: default read-only album/library API check; `--local` read-only DB aggregates; `--controls` changes shuffle/repeat to off but does not play.

## Commands and verification

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo clippy --manifest-path src-tauri/Cargo.toml --features desktop,custom-protocol --bin spotifolder --release -- -D warnings
npm run release
cargo run --manifest-path src-tauri/Cargo.toml --bin phase1_check -- --local
```

Native release linking takes approximately two minutes. Stop the exact running root executable before replacing it. Browser preview: `npm run dev`, port 1421. Native dev: `scripts/app.ps1 -Dev`. Windows background launches use Start-Process -WindowStyle Hidden. Native computer automation is unavailable; native audio/listening acceptance requires the user. Do not treat browser fixture checks, SDK ready, a successful build or CLI API checks as audible playback proof.

No Phase 2 changes were made as part of preparing this handover. Resume with baseline preservation, focused inspection of the plan/current schema and implementation, then Phase 2 work; retain unresolved acceptance evidence.
