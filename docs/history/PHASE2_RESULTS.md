# Spotifolder Phase 2 — Library and Search

Implemented 2026-10-07 (Asia/Singapore) in the root Tauri app. The Phase 1 handover and its unresolved audible-playback gates remain historical evidence, not acceptance for this release.

## Candidate and baseline

Phase 1 executable and exact source copies are preserved under `baselines/phase1-20261007/` (`frontend/`, `rust/`, `spotifolder.exe`). Baseline executable SHA-256: `E2CF60CDF10F211B7FA3E8478BA7A4EB9DD75EEE687DC982A8275B93DE1D8EBA`. No Git repository exists. Credentials were reused without exposing them. Production queue, listening history, settings and database schema 1 are retained; only library/catalogue caches were populated by the live checks.

Final executable: `src-tauri/target/release/spotifolder.exe`, 16,334,336 bytes; SHA-256 `E10D6D3D8BB253E04E610FAF0987648BE44F02571ADA829D773D3CB5B6CDD10F`. Native release build passed. The final source hashes are in `evidence/phase2-release.json`. Process 26576 is running this executable; saved login reached SDK ready without starting playback.

## Implementation

- SQLite-only library snapshots precede background API reads. Library updates preserve the mounted virtualizer and scroll position. Lists show playlists, liked count and saved albums. Track collections and artist albums use bounded virtual rows; filters deliberately reset to the first match.
- Library sync pages every playlist, compares snapshots, recognizes ownership/collaboration, and fetches playlist items only on open/play and only when their snapshot differs. Playlist replacement is transactional, preserves duplicate positions and excludes unavailable items. Failed paging keeps the old collection. Followed or access-restricted playlists show play-only context controls.
- Saved tracks/albums page newest-first until a known ID/date pair. Count mismatch triggers a complete reconciliation at most once per day. Cursors and totals use `sync_state`; metadata is cached as encountered. Album/artist/track caches reuse responses rather than making per-row API calls. Background reads use P3 and the existing shared rate-limit scheduler.
- Ctrl+K search shows local liked-song/playlist matches immediately. Spotify search uses 120 ms debounce, a two-character minimum, generation checks for stale replies, one multi-type request with limit 10, and a bounded normalized-query cache lasting ten minutes. Arrows, Tab/Shift+Tab, Enter, Shift+Enter and Escape operate the palette. Track Enter starts a queue from that result onward; non-track Enter opens its view. Ctrl+Enter reports Phase 3 radio availability rather than pretending to start radio.
- Explicit context playback leaves the saved local queue intact. Its upcoming queue is read-only and fetched once per Queue-view opening. Window focus reads the active device and offers Transfer here. SDK relinked identity is matched against the local playback window; unrelated playback does not mutate the local queue. Reconnect will not resume a saved local queue over an external/remote session. No startup transfer was added.
- Diagnostics include cache hits and request lanes. Native startup records Web API call count at first paint. Like/unlike emits library updates immediately; saved-state checks retain the original added date. History stores the collection/search/external source separately from the preserved local queue. Lists use the smallest available artwork; cached 300 px variants are used for Now Playing when supplied.

## Verification

- TypeScript/Vite production build passed; final bundle about 83 kB JS / 10 kB CSS before gzip. Development fixtures are excluded from production.
- 26 Rust library tests passed. New cases cover query normalization/date order, SQLite cache reads without network, unchanged and followed playlists with zero item requests, duplicate playlist positions, failed-page preservation, incremental ID/date boundaries, removal reconciliation, daily throttling and exclusion of unavailable or podcast search results.
- Core/CLI Clippy and desktop/custom-protocol release Clippy passed with warnings denied.
- First live sync: 19 playlists, 1,720 liked songs, 43 saved albums; 40 Web API calls total (38 P3, one playlist item read, one multi-type search), zero rate limits. Receipt: `evidence/phase2-first-sync.json`.
- Subsequent live sync: cached snapshot read in 8.0504 ms with zero preceding network calls; five calls total (four P3 library calls and one search). Reopening the unchanged playlist made zero item calls. Repeating a normalized search made zero calls. A second focus sync within ten minutes made zero calls. Search returned 10 tracks, 10 artists, 10 albums and 7 playlists. Receipt: `evidence/phase2-warm-sync.json`.
- Browser read-only fixtures: 3,001 library cards rendered only 13 row elements at the observed viewport; End selected Album 1500. An intentionally slower obsolete search reply was ignored after a newer query; all 20 local/remote track rows still matched Black Star. A 10,001-track collection rendered 14–15 rows; End selected its final occurrence. Filtering Black Star reset scroll to zero and selected the first matching row. Ctrl+K showed local results before network results, Tab changed groups, and Enter on an artist opened its albums; opening an album reached Collection. Followed-playlist fixture showed the API restriction note with Play/Shuffle and no track list. These are layout/keyboard checks, not native Spotify playback evidence.

Native startup after the final build: process-to-shell mark **1,098.4 ms**, process-to-first cached-library frame mark **1,236.5 ms**, process-to-SDK-ready mark **2,941.5 ms**. Web API requests at first paint: **0**. The saved startup view was Library. These are process-relative timings, not the smaller renderer-only values. This sample exceeds the 800 ms cold shell and 1,200 ms cold cache budgets; repeated cold/warm launch acceptance remains unpassed. Native receipt: `evidence/phase2-native-startup-first.json`.

## Acceptance still open

1. In the native Phase 2 release, play an owned playlist, album and Liked Songs; check audible output, queue boundaries, shuffle and native list/search shortcuts. Test Shift+Enter queue insertion and search-track continuation.
2. Play a followed playlist and inspect its read-only Queue snapshot. Verify the local queue remains intact. Test phone takeover, focus detection, Transfer here and relinked tracks against real Spotify state.
3. Measure repeated real-library cold/warm launches and scrolling frame timings. The cached CLI query and one native startup sample do not establish the launch budgets or a 5k-track frame-time pass.
4. Verify sustained playback, sleep/network recovery, normal-exit history flushing and the unresolved Phase 1/0 acceptance in their result files. Radio is still Phase 3.

The old Phase 1 process (PID 20120, exact root executable) did not exit after a normal CloseMainWindow request and ten-second wait. It was stopped before replacing the executable. History flushing for that forced shutdown is unverified; this is not a successful normal-exit test.

## API references checked

Spotify's current [February 2026 migration guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide) confirms `/playlists/{id}/items`, the `item` response field, and ownership/collaboration restrictions. The current [search reference](https://developer.spotify.com/documentation/web-api/reference/search) confirms the limit of ten per item type. No old `/tracks` playlist endpoint or batch metadata endpoint was added.
