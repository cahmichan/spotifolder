# Search and cooldown correction - 2026-10-07

The reported trigger was: playback works after launch, but an online search returns a rate limit and then playback fails. The prior scheduler converted every HTTP 429 into a global in-memory block of every Web API request. Restarting forgot this local block. Search also sent a remote request after each 120 ms typing pause. These are confirmed code defects; the original Spotify response reason is not available, so the account-side cause remains unverified.

## Current behavior

- Typing checks cached library matches only. The Search Spotify button makes one explicit search; Enter also searches when there is no selected result. The existing normalized-query 10-minute cache remains. Tab reaches the button; Ctrl Tab moves result groups. Offline mode disables remote search. Radio seed search uses this same dialog.
- A parsed `/error/reason` of `QUOTA_EXCEEDED` pauses the normalized endpoint that returned it. For `/search`, both manual search and Radio resolution are blocked until Retry-After expires. This local policy permits other endpoints to respond independently; it does not guarantee that Spotify accepts them.
- Unrecognized or ambiguous HTTP 429 responses remain global. They still pause playback controls, search, Radio and sync. No automatic 429 retry or cooldown bypass was added.
- Radio preflights `/search` before seed/provider work, avoiding an unnecessary generation attempt during a known search cooldown. This does not solve the previously documented cold Radio request count, latency or recommendation quality failures.
- Cooldown deadlines survive restart in `%APPDATA%\spotifolder\spotify-cooldowns.json`. Saved metadata is endpoint, recognized reason, scope and timestamps/retry duration. Queries, response bodies, credentials and track IDs are not stored. Expired deadlines do not block requests; a shorter later response does not shorten an active cooldown. Load/save failures appear in diagnostics. The old release has no persisted cooldown to migrate.
- Ctrl Shift D opens diagnostics. Refresh reads local diagnostics without calling Spotify; `requests.cooldowns.last_limit` records the latest 429 reason, endpoint and retry deadline. A confirmed quota error is also identified in the search error text.

Spotify documents quota buckets whose membership and limits may change; it does not publish a stable mapping of search versus playback. See [Spotify quota modes](https://developer.spotify.com/documentation/web-api/concepts/quota-modes) and [rate limits](https://developer.spotify.com/documentation/web-api/concepts/rate-limits). The endpoint scope is our local policy, not a claim about Spotify bucket membership.

## Verification

- 51 Rust library tests passed. New tests cover quota/global classification, rejection before auth/network in every lane and already queued jobs, global cooldown after scheduler restart, persisted deadlines, expiry, privacy of stored paths, and visible persistence failures.
- Frontend TypeScript and production build passed.
- Browser fixture: typing Planet shows only Your library; Tab reaches Search Spotify; Enter on that button adds the Tracks/Artists/Albums/Playlists result groups. Screenshot: evidence/search-cooldown-ui.png. This is a development fixture, not a real Spotify search or native audio test.
- Desktop Clippy and native release status and the final executable hash are recorded in evidence/search-cooldown-release.json.
- No Spotify or Last.fm requests were made by this verification. No production cooldown was cleared, and no new native app was launched.

## Run and remaining acceptance

Close the running app and open the root Spotifolder.exe to use the updated build. Start by playing a saved song. Typing in search now stays local. A deliberate online search may still receive a genuine Spotify quota/rate-limit response; the fix records which response it received and applies the corresponding local policy. A general rate limit can still block playback. Do not repeatedly probe the endpoint during its stated cooldown.

Live search response classification, audible playback after a confirmed search quota, and Radio generation acceptance remain unverified. Baseline code/binary are preserved under baselines/before-search-cooldown-fix-20261007; prior release evidence is historical and is superseded by evidence/search-cooldown-release.json for the packaged candidate.
