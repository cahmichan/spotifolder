# Phase 3 playback feedback fix — 2026-10-07

Reported: player says Player ready, but Play and Radio seed selection produce no visible response.

## Evidence and diagnosis

The SDK-ready status establishes connection, not acceptance of a Web API play command. Source inspection found a concrete indefinite-wait path: after HTTP 429, every scheduler lane waited through Retry-After while occupying one of three worker slots. A playback command could hold the queue lock throughout that wait; later queue and Radio starts then waited on the same lock. A search dialog also stayed open while waiting and could obscure the global error. No current native HTTP trace was available, so the reported failure has not been established as exclusively a rate limit.

A separate confirmed wiring bug: Radio's Search for a seed opened ordinary search, where a mouse click/Enter used normal playback. Only Ctrl+Enter started Radio.

## Changes

- Known cooldowns now reject before enqueue and before dispatch, including requests admitted just before a 429 and cooldowns discovered during authentication. They return a visible retry duration; no worker waits out a many-hour cooldown and no deferred play command runs later because of that wait.
- Playback activation shows Starting playback or Connecting to Spotify. Failed activation/dispatch exposes the error and changes that pending status; actual SDK state reports Playing or Paused.
- Search closes before waiting for a play/Radio action, so errors are visible.
- Radio seed search filters to tracks/artists and clicking or pressing Enter starts Radio. Ordinary search keeps its existing play/open behavior and Ctrl+Enter Radio shortcut.
- The original Phase 3 frontend, Rust source, executable and receipt are preserved in baselines/phase3-before-playback-fix-20261007. Phase 1/2 baselines and user credentials/library/history were preserved. The running old executable was renamed in its release directory so Windows could build the replacement without terminating the user's process.

## Verification

38 Rust library tests passed; core/all-target Clippy and TypeScript/Vite build passed. The new regression covers all four lanes returning within 100 ms during a 79,496-second cooldown, zero HTTP attempts, and rejection of an already-admitted job without authentication/network access. The canceled-request regression remains passing.

Browser fixtures verified dedicated seed title/instructions, only track/artist results, and selection dismissing the dialog with a visible activation error. Evidence: evidence/phase3-radio-seed-search-fix.png. This is UI wiring/error visibility evidence, not native playback acceptance. No new Spotify API tests, listening history or radio sessions were created.

Final native release and desktop Clippy passed. Executable: 16886272 bytes, SHA-256 `9B561DAA4A66FCB02FB4E6322AEC1B063DA0A4C276EBA55B255256B6EB0B7566`. Exact source hashes are recorded in evidence/phase3-playback-fix-release.json. Existing live identity/latency/listening/native gates remain open. Rate-limit expiry is not verified and is not bypassed. Runtime cooldown remains process-local; restarting does not establish that Spotify's server cooldown has ended.

## Run updated build

Close Spotifolder completely and launch Start Spotifolder.cmd again. The currently open instance retains the older code until restart. If playback is blocked, record the exact visible error; if it still remains silent, this fix has not established the full native cause.

# Later offline continuation

The Phase 3 playback-fix receipt below remains a historical baseline. The current release adds independent offline work for Phases 4–6; see `PHASE4_6_OFFLINE_RESULTS.md` and `evidence/offline-456-release.json` for the current candidate and its pending acceptance gates.

