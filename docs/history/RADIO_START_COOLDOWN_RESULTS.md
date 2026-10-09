# Radio start and cooldown status correction - 2026-10-08

The user reported Radio remaining on Playing and supplied a readable search error: `Spotify quota exceeded for /search; retry in 1408 seconds. This endpoint is paused.` That is evidence of a confirmed Spotify QUOTA_EXCEEDED response for search, rather than the previously unclassified 429. Radio uses search to resolve candidate songs. The reported retry interval was 23 minutes 28 seconds at that moment; expiry does not guarantee the next request succeeds.

## Correction

The frontend previously activated the Spotify player before asking the backend to start Radio. Player status changes could therefore appear before the Radio cooldown check. A failure before generation was handled only by the global error display, leaving the Radio panel without a clear start error.

- Radio checks a new native `radio_available` command before player activation. It reads scheduler cooldowns locally; it does not authenticate or send a Spotify request.
- The native `radio_start` command checks again before locking/changing the queue, stopping an existing session or spawning generation. The existing build-time preflight remains, covering a cooldown recorded after admission.
- The Radio panel displays checking status and catches all start failures as readable errors. A known search/global cooldown is also projected into the native Radio snapshot so reopening the panel shows it.
- A pending initial snapshot cannot overwrite a newer Radio event or frontend failure.
- The bottom player status still describes the actual player/current music. Playing there is not evidence that a new Radio station was generated.

Existing playback, queued songs, Spotify cooldown deadlines and credentials are preserved. This change does not remove Spotify quotas or resolve the previously documented cold Radio latency/request-count/quality gates.

## Verification and release

- Seven frontend tests passed: four message-format regressions and three Radio sequencing tests. A simulated native quota error preserves its object/message and makes zero activation/generation calls; successful checks precede activation/start; an activation failure cannot start generation.
- TypeScript/frontend build, desktop Clippy with warnings denied, native release and packaging results are recorded in evidence/radio-start-cooldown-release.json.
- No Spotify or Last.fm requests were made by verification. The running native app was left open. Audible Radio generation and native visual acceptance remain unverified.
- Previous frontend/Rust source and executable are preserved in baselines/before-radio-start-cooldown-fix-20261008.

Close the current instance and reopen the root Spotifolder.exe to load this update. During a known search cooldown, opening Radio should display the quota message; attempting to start Radio should return that error without activating the player or starting generation. Wait until the reported deadline before deliberately trying online search/Radio again.
