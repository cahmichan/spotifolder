# Phase 1 core player — implementation and acceptance

Date: 2026-10-07. The user explicitly authorized Phase 1 despite unresolved Phase 0 gates. This report does not waive or pass those gates.

## Candidate

The root Tauri 2 / Rust / SolidJS app is separate from the preserved Phase 0 playback spike. `Start Spotifolder.cmd` now launches the root release; `Start Phase 0 Playback.cmd` retains the earlier test. No installer is produced at this phase.

Current corrected release: `src-tauri/target/release/spotifolder.exe`, 15,609,344 bytes. SHA-256: `E2CF60CDF10F211B7FA3E8478BA7A4EB9DD75EEE687DC982A8275B93DE1D8EBA`. Launched as PID 20120.

The first candidate (SHA-256 `E488DFEB702A81D28DEFFF20907DCF735558947A59FC8183A591F84B836BA51E`, PID 34048) failed the user's album test with HTTP 411 and a pending browser sign-in. That process was stopped for replacement. Empty write requests now send Content-Length: 0; successful void controls accept non-JSON response bodies. A live check selected the Spotifolder device, set shuffle false and repeat off, and verified both through GET /me/player: four calls, success, no playback started. Login can now be cancelled, and a valid cached access token remains usable while browser login waits. These repairs do not establish audible playback acceptance.

Corrected launch ID `1791341619981.541`: DB opened at 36.8 ms, first paint at 622.5 ms, interactive at 622.8 ms, and SDK ready at 2,273.9 ms. Saved login reached ready without a fresh browser login. This sample meets the cold shell and SDK targets; repeated cold/warm acceptance remains open.

First native launch, launch ID `1791340950402.7397`: database opened at 44.4 ms; shell first-paint mark arrived at 787.7 ms; interactive at 788.2 ms; SDK ready at 3,226.4 ms. The shell sample is below the 800 ms cold target, but this is one launch, not a cold/warm budget pass. SDK readiness exceeded the 3 s target by 226 ms. Multiple cold/warm samples and performance follow-up remain required.

Native bootstrap successfully reused saved login and reached SDK ready without transferring playback. The read-only DB inspector reports schema 1, WAL, no production history rows and no saved queue before the user's first playback test. No CSP-violation marks were observed during this startup; playback acceptance is still pending.

Single-instance process check: a second launch (PID 35260) exited, leaving only the original PID 34048 for this executable. Window focus behavior still needs the user's visual confirmation.

## Implemented

- PKCE login and Credential Manager token reuse through the shared auth module. SDK loading follows shell paint. Startup does not transfer playback. Renew-login banner uses the production database's grant timestamp when known; a Phase 0 login has no production grant timestamp until renewed.
- Prioritized Rust request scheduler, maximum three in flight, one 401 refresh, bounded retries, shared Retry-After blocking, background cooldown for QUOTA_EXCEEDED, 429 event and per-lane request counters. Rust performs Web API calls; JS receives access tokens only for the SDK.
- Transactional SQLite schema version 1: all 12 tables in PLAN.md §6, WAL, NORMAL, foreign keys, one writer and two readers. Production file is `%APPDATA%\spotifolder\spotifolder.sqlite`; the Phase 0 radio database is unchanged. Daily housekeeping is checked locally in the background.
- Local queue with occurrence keys, current + 20 upcoming playback window, boundary application of edits, low-window refill, play-now and near-end play-next, repeat Off/All/One, local shuffle and canonical unshuffle. Queue, volume and view are persisted. Restoring a queue does not start playback.
- History records real play-event rows for completed/skipped/stopped sessions; explicit skip takes precedence over completion. Pause timeout is 30 minutes, and normal app exit flushes an open event. Force-killing the process cannot flush it.
- Library starter-album entry, editable virtualized Queue, Now Playing pane and bottom bar, artwork/metadata, monotonic position/seek, volume, like/unlike, History and Settings.
- Keyboard map for available core actions, text-input guards, queue-only destructive keys, focused-button Enter, modal Tab wrapping. Ctrl K is link entry until Phase 2 search. Ctrl Enter opens the Radio destination; actual stations remain Phase 3. Search/library/radio implementation is not claimed.
- Single-instance focus, window-state plugin, release devtools/context-menu/browser-accelerator restrictions, navigation allowlist, external Spotify track links through the system opener, and structured rotated diagnostics without credentials.

## Verified evidence

| Check | Result |
|---|---|
| npm install | 80 packages audited, zero reported vulnerabilities |
| TypeScript and Vite production build | Pass; production JS about 67 kB, CSS about 8 kB before gzip |
| Rust library tests | 19/19 pass, including real-wire empty write headers, void-response decoding, and cached-token access during login |
| Core and CLI Clippy | Library and phase1_check pass with warnings denied |
| Desktop release Clippy | Desktop/custom-protocol features and spotifolder binary pass with warnings denied |
| Native release compilation | Pass for the final candidate hash above |
| Live starter album read | Spotify returned Radiohead / The Bends / 12 playable track IDs |
| Live saved-item read | GET /me/library/contains succeeded; no library item was changed by this check |
| Read-only API check budget | 2 calls total, including saved-item check |
| Live repaired controls | Four calls verify device, shuffle false and repeat off; audio start remains user-owned acceptance |
| SQLite integration test | Real SQL rows contain completed, skipped, stopped in an isolated temporary test database |
| Queue boundary test | Reorder remains pending until a boundary, then the new first upcoming song becomes current |
| Queue occurrence/order tests | Duplicates, native previous, shuffle restoration after insertion/removal, repeat with edits and persisted restore pass |
| Browser layout fixture | 10,000 upcoming entries; nine row elements rendered at the observed viewport; End selects row 10,000 and scrolls there |
| Browser filter | Black Star filter leaves 833 matches and renders nine rows, all named Black Star |
| Browser keyboard button | Enter closes the focused link-entry Close button |

The browser fixture is development-only and cannot invoke Rust or play music. Its import is removed from the production bundle. Browser checks do not establish native playback or release WebView2 shortcut behavior.

Live API check: `%APPDATA%\spotifolder\phase1-album-check.json`. It stores public metadata and sanitized results, not credentials. The implementation uses Spotify's [album endpoint](https://developer.spotify.com/documentation/web-api/reference/get-an-album) and [URI-based library endpoint](https://developer.spotify.com/documentation/web-api/reference/save-library-items).

## Acceptance still required

1. In the native release, play the full starter album through the local queue. Confirm audio, artwork, progress, pause/seek, next/previous and volume.
2. Reorder/remove upcoming tracks during playback, then confirm the next audible track follows the edited queue. Also test appended links, shuffle/unshuffle and repeat modes, including duplicated songs.
3. Skip a track, let another reach its natural end, close normally and inspect the production play_event rows. The SQL unit test above is isolated evidence, not a live listening acceptance.
4. Close/reopen normally and verify saved queue/volume/window state, saved login, and no automatic takeover of another device. Launch a second instance and verify focus rather than a second player.
5. Verify native Ctrl P/F, F5/F12, Ctrl Shift I and Alt Left are inert. Verify available core shortcuts and no CSP violations during playback.
6. Record multiple cold/warm shell launches against the 800/300 ms budgets, SDK readiness against 3 s, and play latency samples. Passing a build is not passing those budgets.

Reconnect code handles SDK not_ready, online recovery and return after more than five minutes hidden. Sleep/network/phone recovery and automatic device-404 recovery still need acceptance and follow-up; the error path currently provides explicit reconnect. Cache-hit instrumentation will be added with the Phase 2 collection caches. Sustained playback, media keys, audible reissue gaps and Phase 0 radio identity/quality findings remain in `spikes/phase0-next-steps.md`.

## Local inspection

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo run --manifest-path src-tauri/Cargo.toml --bin phase1_check -- --local
Get-Content "$env:APPDATA\spotifolder\logs\perf.jsonl" -Tail 20
```

The local inspector opens the production DB read-only and reports schema, journal mode, saved queue and history aggregates. It makes no Spotify calls.
