# Phase 0 evidence — 2026-10-07

Status: Phase 0 prototypes implemented; offline builds/tests pass. **Phase 0 has not passed. Phase 1 is blocked on the playback and radio gates in PLAN.md §9.**

## Setup

- Rust stable x64 MSVC installed.
- Node/npm, C++ Build Tools, Windows SDK and WebView2 Evergreen were detected locally.
- Spotify Client ID and Last.fm key supplied by the user are configured in an ignored root `.env`.
- Registered redirect setup uses `http://127.0.0.1:8888/callback`, because the dashboard rejected the portless URI. Fixed port is an intentional Phase 0 adjustment.
- Read-only dashboard inspection confirms the app is in Development Mode and has the port-8888 callback, Web API and Web Playback SDK selected.
- Credentials are never included in this report.

## Offline and service checks

| Check | Result |
|---|---|
| TypeScript + production frontend build | PASS |
| Rust core tests | PASS: 6 tests (PKCE vector, callback guard, normalization, variants, resolver, duplicate/diversity rules) |
| Tauri Rust code check | PASS; final debug executable also compiled with native WebView2 restrictions |
| Tauri debug build | PASS |
| Tauri release build | PASS: optimized Windows executable built with tauri build --no-bundle |
| Rust core Clippy | PASS: all targets, warnings denied |
| Last.fm key/API reachability | PASS: live track.getSimilar returned 100 candidates; 1 network call, 0 cache hits |
| Native window launch | PASS for startup only: release process 9464 responded and emitted first_paint; Spotify login/audio pending |
| Browser layout preview | PASS: inspected rendered controls and screenshot; preview deliberately disables native-only functions |

Initial release executable: `phase0-playback/src-tauri/target/release/spotifolder-playback-spike.exe` (11,557,888 bytes).

SHA-256: `3365C49419D12633548AC177EDEF07B75C94DE34600241AF640418BBE905610A`.

**Current release after progress-bar repair:** same path and size; SHA-256 `39F5F0842F0357FD85A6E0B1E07919B7FEB7401A60610DA6EFB7103E4E393FE8`. Restarted as process 26976. First-paint event was observed at **729ms** process-relative / **79ms** frontend-relative. One faster rerun does not establish the planned warm/cold budget.

First observed release launch: process start → first-paint event **2,072 ms**; frontend-reported first paint **111 ms**. The process-level observation exceeds the planned 800 ms cold-start target. This single measurement has not been classified as cold/warm or profiled; retain it for comparison rather than calling the startup budget passed.

## Playback checklist

All rows are **pending live validation**. A compiled binary or window launch is not a playback pass.

| # | Test | Result / measurement |
|---|---|---|
| 1 | PKCE login / Credential Manager | User completed login; native log shows SDK ready. Separate radio CLI successfully refreshed the saved Credential Manager token. Login/token-storage portion confirmed. |
| 2 | Restart and refresh without browser | PASS for observed updated-release restart: saved login restored; native SDK ready event at 2,549ms process-relative without new browser login. |
| 3 | SDK ready ≤5s / no CSP errors | SDK ready confirmed in native log. Timing includes user login delay and is not a connect-duration measurement. No CSP errors appeared in the observed event log; full playback still pending. |
| 4 | Transfer + audible track ≤2s | User confirms audio is playing in the native test app. Exact play latency is recorded below when available; host/license acceptance demonstrated for this playback only. |
| 5 | Three full tracks / no skips | Pending |
| 6 | Controls <500ms / correct state | User tested two songs and confirms seek, volume, next and previous work. Native events show seek/next/pause/resume acknowledgements at 2–29ms; exact audible timing and remaining controls still need validation. |
| 7 | Window re-issue gap <300ms / position ±1s | Pending |
| 8 | Phone → app transfer | Pending |
| 9 | Spotify Desktop absent; reboot and repeat | Pending |
| 10 | Minimize 15min + hide 15min | Pending |
| 11 | Cold launch + keyboard first play | Pending |
| 12 | Continuous playback >60min / token renewal | Pending |
| 13 | Sleep 5min / network off 30s; recovery ≤10s | Pending |
| 14 | Media keys + volume flyout | Pending |
| 15 | Release repeats steps 3–7 | Pending |
| 16 | Startup, ready, play latency, total memory | Pending |

## Radio checklist

The user supplied ten song seeds across The Marías, Clairo, Mitski, Radiohead and Oasis; “First love” was explicitly confirmed as Mitski's “First Love / Late Spring.” Saved in `phase0-radio/seeds.json`. All ten seeds have now been evaluated at 0.2 and 0.8. Two obscure choices remain unmarked; listening ratings are pending. `--check-lastfm` uses an illustrative seed only, not a quality pass.

| Seed | 0.2 exact / calls / kept | 0.8 exact / calls / kept | Gate |
|---|---|---|---|
| The Marías — No One Noticed | 5/30 exact; 34 calls; 20 tracks; 14,205ms; kept pending | 7/30 exact; 19 calls; 25 tracks; 12,092ms; kept pending | FAIL quantitative confidence gate; first station also undersized |
| The Marías — Sienna | 6/30 exact; 21 tracks | 11/30 exact; 25 tracks | FAIL confidence |
| Mitski — Heaven | 15/30 exact; 25 tracks | 21/30 exact; 25 tracks | FAIL confidence |
| Clairo — Juna | 25/30 exact; 16 tracks | 21/30 exact; 17 tracks | FAIL confidence / undersized |
| Mitski — First Love / Late Spring | 16/30 exact; 25 tracks | 22/30 exact; 25 tracks | FAIL confidence |
| Radiohead — Black Star | 15/30 exact; 18 tracks | 19/30 exact; 23 tracks | FAIL confidence / undersized |
| Radiohead — Street Spirit (Fade Out) | 15/30 exact; 18 tracks | 20/30 exact; 22 tracks | FAIL confidence / undersized |
| Radiohead — Jigsaw Falling into Place | 17/30 exact; 19 tracks | 19/30 exact; 24 tracks | FAIL confidence / undersized |
| Oasis — Champagne Supernova | 8/30 exact; 13 tracks | 7/30 exact; 19 tracks | FAIL confidence / undersized |
| Oasis — Married with Children | 9/30 exact; 13 tracks | 6/30 exact; 18 tracks | FAIL confidence / undersized |

Limitations: no personal library/history signals until Phase 1; track-similarity entries may lack listener counts; actual listening quality requires user ratings. No Phase 1 implementation has started.

### First radio finding

Both first-seed reports attempted 30 candidates. The low exact count is primarily **ambiguous artist names**, not a normalization miss: Spotify artist search returned three different IDs named “Not For Radio.” Per the plan, multiple exact normalized artist-name matches yield confidence 0.7, so resolved tracks for that artist do not count toward the confidence-1.0 gate. The result is preserved rather than relabelled as an exact match. Resolution needs stronger identity evidence or an explicitly revised gate before Phase 1 can be considered.

Original reports: `%APPDATA%\spotifolder\radio-results\station-1791338313342.json` and `station-1791338327662.json`. The second station shares caches from the first; its request count is not a cold-cache observation. The full ten-seed evaluation completed after one run stopped on “Cannot reach Spotify login service” at Sienna/0.8; repeating that seed succeeded without re-login. The batch was then resumed from the third seed with `-StartIndex 2`. Original reports and failures are retained.

Summary: **0/20** stations passed the 85% confidence-1.0 requirement; **6/20** produced 25 tracks. Latest observed runs used 0–36 Spotify calls; these include shared/warm caches and do not establish isolated cold budgets for every seed. No duplicate URI or nonempty ISRC groups were found in those 20 station outputs. Detailed latest-run metadata is in `phase0-radio/evaluation-summary.json`; original full reports remain under AppData. Listener ratings have not been collected, so there is no subjective quality pass.

The first top-30 pool is crowded with tracks from a few artists. The seed-artist cap and deduplication then leave fewer than 25 tracks despite a larger candidate pool. Under the current “resolve only top 30” rule, this can require more diverse candidate selection before resolution or a bounded refill. That is a finding for the next radio iteration; current quantitative gate failures are not waived.

Developer-server repair: Vite initially watched Rust target output and hit Windows EBUSY on a compiled executable. `vite.config.ts` now excludes `src-tauri/**`; the repaired server stayed running through a Rust code check and was then shut down. This does not affect the standalone release app.

### Playback feedback and repair

The user tested **two songs**, confirmed audible playback, seek, volume and next/previous, and reported that the progress slider stayed still. The SDK emits state events rather than a continuous position stream. The frontend now interpolates position from the latest SDK snapshot and a monotonic clock, stops advancing when paused/loading, clamps to duration, and suspends the animation when hidden. Scrubbing uses a captured target and is not overwritten by animation. Updated release compilation passed and the app was restarted. **The user explicitly confirmed that the repaired bar advances and pauses correctly.**

After the restart, the SDK reported “Cannot perform operation; no list was loaded.” The prototype restores login but does not restore its input track list or transfer playback automatically. Paste the test tracks again and use **Transfer here & play** before next/previous. This control-before-load error is recorded; it is not counted as a full-track playback failure.

Observed play-to-playing-event samples before the repair: **2,484ms** and **1,613ms**. The first exceeds the 2s Phase 0 criterion; do not mark the latency gate passed based on audio alone. These samples are event timings, not direct audible measurements.
