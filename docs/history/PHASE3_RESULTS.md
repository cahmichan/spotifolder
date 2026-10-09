# Spotifolder Phase 3 — Radio v1 and Library scrollbar

Implemented 2026-10-07 (Asia/Singapore). The current launcher includes the later playback feedback fix; see [PHASE3_PLAYBACK_FIX_RESULTS.md](PHASE3_PLAYBACK_FIX_RESULTS.md) and `evidence/phase3-playback-fix-release.json`. The original release described below is preserved in `baselines/phase3-before-playback-fix-20261007/`. Implementation is complete; native playback, listening quality and performance exit gates remain open. No Phase 4 penalties were added.

## Baseline and release

All Phase 2 source hashes in `evidence/phase2-release.json` and the executable hash matched before editing. Exact frontend/Rust sources, receipt and executable are preserved in `baselines/phase2-20261007/`; Phase 1 was not overwritten. Phase 2 executable SHA-256: `E10D6D3D8BB253E04E610FAF0987648BE44F02571ADA829D773D3CB5B6CDD10F`.

Final executable: `src-tauri/target/release/spotifolder.exe`, 16889856 bytes; SHA-256: `B15666CCD1E88D3D7D218A1F7D9B7559745EEF6886DD0C1BFED09D80505830D2`. Executable, source and build-configuration hashes are recorded in `evidence/phase3-release.json`. Build output is in `evidence/phase3-release-build.log`. The native release was built but not launched for live acceptance after Spotify returned a long Retry-After. Credentials were reused without printing them. Production schema remains 1; no database migration, prototype import, library mutation, queue replacement or fabricated listening history was performed by the checks.

## Implementation

- Track and Artist Radio use Last.fm and the existing production Spotify scheduler at P2. The production Last.fm provider uses the single DB writer for caches; its prototype connection remains isolated in the CLI. Requests are spaced at least 250 ms apart. Similarity and positive/negative resolution payloads have 30-day expiry, with the existing resolution ledger retained.
- The v1 scorer uses liked/history familiarity, completed artist plays and unheard tracks. Matching liked tracks are injected at the strongest candidate artist similarity. Recent plays and session exclusions are checked before resolution where cached identities permit, and again after resolution. Deduplication checks Spotify ID, ISRC and normalized primary-artist/title together. Unavailable/local/non-track search items are rejected.
- The scored resolution shortlist is capped at 30 and reserves artist diversity: four candidates per artist, three for a track seed's artist. Seed IDs and unique cached artist/title identity evidence can bind same-name artist searches to the known Spotify ID. Multiple exact normalized names still mean confidence 0.7; an absent bound ID is unresolved. The strict 85% confidence-1.0 gate was not weakened.
- A station requires an initial 15 tracks. Below five **radio-tagged** upcoming occurrences, one background refill builds 15 more. Up to 15 resolution slots come from the anchor and 15 from the last three completed radio tracks; sequencing takes eight anchor tracks and seven from the evolving pool. With no completed tracks, the anchor supplies the batch. Session exclusions and recent sequencing context survive refills. A later early skip also removes an earlier completion of the same track from evolving seeds. Insufficient surviving data produces an error and keeps playable music.
- Task cancellation plus a generation check prevents stopped/replaced sessions from appending late results. Stop preserves audible/current/upcoming songs and cancels generation; startup restores queue occurrences without restarting radio. Local replacement, context playback, remote/unrelated takeover, clear and logout stop generation. Seed reads/builds are timed out; refill errors get at most three failed attempts with backoff, and Spotify Retry-After takes precedence.
- Every generated occurrence carries its radio session ID through queue edits, shuffle, repeat and restore. Manually added occurrences remain outside radio metrics/refill seeds. `radio_session` and `play_event.radio_session_id` use existing tables/writer and normal-exit recording. The existing queue occurrence IDs, playback-window editing and end-reason rules remain in use.
- Radio view has current-track/current-artist buttons, seed search, five slider detents, both persisted toggles, stop/retry and sparse-data artist-album fallback. Ctrl+Enter works from Queue/Collection selections and track/artist search results; Artist view also has Start artist radio. Diagnostics include radio-lane calls, cache hit rates and per-session early-skip rate. The denominator is completed+skipped events; the numerator is skipped with played_ms <30,000. Stopped events are excluded; no ended events yields null.
- Library and track containers share a slim green-grey thumb and a track matching `#121614`, with modest hover contrast and a Chromium fallback. List geometry and virtualizer behavior are unchanged. Help/README copy is updated. The exact shortlist/anchor/stop/cache decisions are documented in the Phase 3 reconciliation at the end of `PLAN.md`.

## Offline and browser verification

37 Rust library tests passed. They cover confidence-preserving identity binding, variant rejection, scorer terms, dual-key deduplication, sequence context, shortlist diversity, unknown-track artist fallback, completed-only seeds, production cache expiry, real SQL session history, a 15-track cached initial batch and rolling batch, session exclusion, failure preservation, single-refill claiming/cancellation, cancellation during scheduler cooldown, bounded retry claims and occurrence attribution through manual inserts/shuffle/repeat/restore.

TypeScript/Vite build, core/all-target Clippy, desktop/custom-protocol release Clippy and native release build and final radio_cli/phase3_check release builds passed. The final frontend is approximately 87 kB JS and 11 kB CSS before gzip. No new dependencies were installed. Browser fixtures remain excluded from production.

Browser evidence: `evidence/phase3-library-before.png`, `phase3-library-after.png` and `phase3-radio-ui.png`. The original bright default scrollbar strip is visibly gone. Computed Library style is thin with thumb `rgb(70,89,72)` and track `rgb(18,22,20)`. End selected Album 1500 at scrollTop 191645.45; Home and PageDown selected Playlist 10; filtering Album 1500 reset scrollTop to zero and rendered one row. Thumb dragging moved scrollTop to 100909.09; wheel scrolling moved it to 101700.91. Only 12–18 library rows were mounted at these positions. Radio controls, labels, five-detent range and default toggles render in the browser. These checks do not prove native WebView2 appearance, native playback, background-sync retention or audible refill behavior.

Read-only Phase 2 regression: 19 playlists, 1,720 liked tracks and 43 albums remain cached; snapshot took 11.3766 ms with zero network calls. A subsequent local snapshot recorded schema 1, 21 history rows and zero radio sessions (`evidence/phase3-local-snapshot.json`). The live harness does not start playback or create sessions/events.

## Live radio evaluation — partial, then rate limited

The interim CLI was run with independently empty caches for each seed/detent and the same cache for its immediate warm repeat. Sixteen reports completed: the first four supplied seeds, at 0.2/0.8, cold/warm. The evaluated executable is preserved at `evidence/phase3-radio-20261007-115033/radio_cli-evaluated.exe`, SHA-256 `291506D32D24DF608511A0A13A2F7CC52B3187AA1D0CE503D3760D671D24EF2E`.

| Seed | 0.2 exact / size / cold calls | 0.8 exact / size / cold calls |
|---|---|---|
| The Marías — No One Noticed | 18/30 · 25 · 40 | 16/30 · 25 · 48 |
| The Marías — Sienna | 19/30 · 25 · 40 | 17/30 · 25 · 47 |
| Mitski — Heaven | 15/30 · 25 · 38 | 21/30 · 25 · 41 |
| Clairo — Juna | 19/30 · 25 · 39 | 22/30 · 25 · 44 |

All eight cold stations produced 25 tracks, with no duplicate ID/ISRC groups across cold or warm reports. Cold calls were 38–48, within the per-station 60 cap, but elapsed time was 15,853–23,488 ms: the eight-second target **failed**. Immediate same-seed warm repeats made zero Spotify calls, with 100% similarity/resolution cache hits and 5–8 ms elapsed. This is immediate replay cache evidence, not the two-week warm workload gate. Confidence-1.0 was 50–73.3%; **0/8** cold stations passed the strict 85% gate. Diversity improves station completeness but does not establish taste quality or identity acceptance.

Full reports and summary are in `evidence/phase3-radio-20261007-115033/`; aggregate scope is in `evidence/phase3-live-summary.json`. The harness predates the final production library/history/occurrence integration and later safe-primary-artist parsing, so it is not final production acceptance. An earlier invalid batch (`phase3-radio-20261007-114954`) used a PowerShell UTF-8 reading error for accented seed names; it is preserved but excluded from valid results. The script now reads JSON explicitly as UTF-8 and limits cumulative calls (default 200), in addition to 60 per station.

Spotify returned `retry in 79496 seconds` (about 22 hours) during the next evaluation and the production-service read-only live check. Both stopped; no further API checks were made. The final production-service live check therefore did not pass. Its partial writes were radio/catalogue caches only; no session, listening event or playback was created. The exact retry expiry was not independently recorded; respect Spotify's current Retry-After before any resumed checks. The final native app was not launched because startup would issue background Spotify reads.

## Acceptance still open

1. Finish the remaining six seeds at both detents after Spotify permits requests, in bounded batches. Recheck final production identity/scoring, artist seeds, sparse errors and independent cold/warm cache behavior. Missing Last.fm listener counts remain a scoring limitation; listener ratings and two obscure designations are still pending.
2. Run **10 real listening sessions**. Measure early skips and the actual upcoming low-water/latency behavior. Neither the <25% early-skip gate nor maintenance of at least five upcoming has been established. A below-five trigger alone does not satisfy the stronger low-water gate.
3. Verify native WebView2 scrollbar colour/hover/drag, Library/Collection/Artist keys, filtering and background-sync scroll retention. Native UI automation was unavailable in this session, so browser screenshots are the only visual acceptance evidence.
4. Test audible track/artist radio, current/selection/search starts, slider-next-refill behavior, stop/replace while building, manual inserts, shuffle/repeat, queue exhaustion/refill recovery and per-session history through normal exit/restart.
5. Carry forward every unresolved Phase 1/2 native acceptance item: owned/followed collection playback, takeover/transfer/relinked tracks, sustained/sleep/network recovery, normal-exit flushing and repeated startup/frame budgets. No earlier gate was converted into a pass.

Launch the built app through `Start Spotifolder.cmd` after the Spotify cooldown. No new login or credentials are needed.


## API references checked

Last.fm's official [track.getSimilar](https://www.last.fm/api/show/track.getSimilar) and [artist.getTopTracks](https://www.last.fm/api/show/artist.getTopTracks) references support the retained v1 candidate methods. Spotify's [February 2026 migration guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide) documents the reduced search limit; the resolver continues to request five results. No removed recommendation/top-track/batch endpoint or additional provider was introduced.




