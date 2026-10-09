# Phases 4–6: offline progress

Prepared 2026-10-07 in `C:\Users\admin\Downloads\Spotifolder`. The user authorized continuing while Spotify is unavailable. These changes advance local implementation; they do not pass the earlier live playback, radio quality or performance acceptance gates.

Later candidate: Add to queue is documented in `ADD_TO_QUEUE_RESULTS.md` and `evidence/add-to-queue-release.json`. This offline-phase receipt remains the preserved preceding baseline; its pending gates still apply.

## Run without Spotify

Close the current app, then double-click **Start Spotifolder Offline.cmd**. It starts the release with `--offline`: saved library/queue/history remain available, sign-in and SDK connection are disabled, the request scheduler rejects every Spotify lane before authentication or dispatch, and background sync/refill maintenance does not start. It cannot play music. Restart through **Start Spotifolder.cmd** to reconnect later. Single-instance behavior means launching a second instance focuses the existing app; it does not change its mode.

Offline browsing may still fetch cached artwork URLs when displayed; this is not a fully disconnected network sandbox. Local edits/preferences can still persist. No live Spotify or Last.fm requests were made for this work, and the native app was not launched during verification.

## Phase 4: evaluation prepared, scoring held

There are zero recorded radio listening sessions in the inspected production cache. Optional v2 scoring remains unimplemented and disabled because the plan requires skip evidence to justify it.

`phase4_check` opens production SQLite read-only. Supply a JSON file with disjoint `v1` and `v2` session ID arrays. It rejects unknown, duplicate or overlapping sessions, excludes sessions with no completed/skipped events, and compares the mean of per-session early-skip rates. Early means a skipped event below 30 seconds; stopped events are excluded. At least ten valid sessions per cohort and a five percentage point improvement are required. A passing numeric result still requires controlled review of balanced seeds/settings and does not enable anything.

```powershell
./src-tauri/target/release/phase4_check.exe ./evidence/phase4-cohorts.template.json
```

The empty template reports `pending_listening`; it is not an A/B experiment or acceptance result.

## Phase 5: Windows preferences implemented

Settings offers **Use media keys for Spotifolder** and **Start with Windows**, both off by default. Media keys use the planned Tauri global-shortcut fallback for play/pause, next and previous; only key presses invoke existing player controls. Registration failures are shown and partially registered keys are released. Disabling unregisters the three keys. Enabled preferences persist, with restoration errors displayed on the next launch. Offline startup does not restore media keys automatically.

Start with Windows reads/writes only the `Spotifolder` value in the current user's Run key. The executable path is quoted. Opening Settings does not write it, and startup does not autoplay. No startup entry was enabled or native shortcut registered during verification.

Settings also shows a renewal reminder based on the stored last sign-in timestamp. It is a reminder, not verified token expiry. Native media-key operation, startup after Windows sign-in and renewal flow need live/manual acceptance. SMTC metadata/overlay is deferred; the fallback does not provide it. Tray/hide behavior remains deferred because the Phase 0 hidden-playback gate has not passed.

The browser fixture confirms labels/default unchecked controls and layout only. See `evidence/offline-456-windows-settings.png`; it does not test the Windows integrations.

## Phase 6: measured cache improvement

`phase6_check` opens production SQLite read-only, takes a transactionally consistent temporary backup, and profiles the copy. It separately creates a synthetic 10,000-track database. It makes zero Spotify requests, does not authenticate, and reports counts/timing/payload sizes rather than track contents. Each operation has 50 samples. Existing liked-song indexes are used; no schema/index changes were justified.

Release measurements before/after:

| Operation (p95 milliseconds) | Before | After |
|---|---:|---:|
| Real-cache local search, 1,720 liked tracks | 4.3531 | 0.2402 |
| Synthetic local search, 10,000 liked tracks | 17.8363 | 12.7311 |
| Real-cache liked collection | 5.1646 | 4.8233 |
| Synthetic liked collection | 21.3356 | 22.3253 |

Local search now scans compact identity/name/artist rows and hydrates full metadata only for the first ten matching tracks. It reads playlist cards directly instead of loading the full library snapshot. Unicode normalization, ordering and result limits are retained. The synthetic query has no matches, so it measures the full scan; the real query returns matches. These are single-run local measurements, not native startup guarantees. The synthetic full collection remains slightly over the 20 ms query target, with a roughly 1.9 MB payload; no unmeasured rendering or IPC rewrite was attempted.

```powershell
./src-tauri/target/release/phase6_check.exe
./scripts/mem.ps1 -RootProcessId <running-release-process-id> -Samples 1800 -IntervalSeconds 1
```

The memory script validates the exact workspace executable and includes its descendant WebView processes. No running native app was available, so memory/CPU sampling was not completed. SDK timing, repeated cold/warm startup, 30-minute idle memory, playing CPU, artwork/rendering and sustained playback remain open.

## Verification and provenance

- 44 Rust library tests passed, including offline requests across every lane, evaluation gates, Windows helper validation and Unicode search ordering/full metadata.
- Frontend production build, core/all-target Clippy, desktop check and release evaluation/profiling tools passed. Final native release and desktop release Clippy are recorded in `evidence/offline-456-release.json`.
- Profile evidence: `evidence/phase6-profile-release-before.json` and `evidence/phase6-profile-release-after.json`. Both report zero Spotify calls.
- Baseline: `baselines/phase3-before-offline-456-20261007/` preserves the prior source/executable. Its executable SHA-256 is `9B561DAA4A66FCB02FB4E6322AEC1B063DA0A4C276EBA55B255256B6EB0B7566`.
- No production database migration, listening-event fabrication, live API evaluation or system preference enablement occurred. The rate/quota limitation itself remains unresolved.

Continue with native acceptance and authentic listening evidence when Spotify access returns. Keep v2 scoring and tray work gated by their recorded prerequisites.
