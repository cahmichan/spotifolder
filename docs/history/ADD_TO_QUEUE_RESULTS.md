# Add to queue — 2026-10-07

The user requested a Spotify-style Add to queue function. Collection rows and track search results now expose a text button, and pasted links use the same action. Shift+Enter in search/collection/queue also adds the selected song. Adding does not navigate away or interrupt playback; success shows a confirmation with View queue. Search keeps failure messages visible inside its dialog. Enter/Space on the button activates the queue action rather than playback shortcuts.

For Spotifolder's local playback, explicitly added songs are inserted in FIFO order before the remaining collection/Radio tracks. They are marked Queued, stay in order when shuffle is toggled, and retain duplicate occurrence identities and persistence. An empty queue stays stopped until a queued row is played. Existing Play next remains an immediate-front insertion. Queue changes reach Spotify through the existing track-boundary handling; adding a cached song itself makes no Spotify request. Uncached songs/album links can require catalogue requests.

For external/context playback, a single song is forwarded to Spotify's active-device queue using `POST /me/player/queue`, without transferring the device or replacing playback. Multi-song/album additions in that mode report that songs must be added individually. External queue ordering is controlled by Spotify and its view can be refreshed. Network/server retries are disabled for this non-idempotent POST to avoid adding duplicates after an uncertain response. Existing auth/cooldown handling applies. See the [official endpoint documentation](https://developer.spotify.com/documentation/web-api/reference/add-to-queue).

Verification: 46 Rust library tests pass, including FIFO-before-context, shuffle/restore/removal, duplicate identities, empty-queue behavior and legacy entry compatibility. Frontend production build and desktop Clippy with warnings denied pass. The final native release/receipt is `evidence/add-to-queue-release.json`. Browser fixtures verified visible controls and Enter activation of the queue button; their intentional write rejection remained visible and search stayed open. They do not verify native audio or the external endpoint.

No Spotify/Last.fm requests were made during this work. The user's running app was left running; its executable was renamed to `src-tauri/target/release/spotifolder-before-add-to-queue-20261007.exe` so the new release could build. Close the existing app when ready and launch **Start Spotifolder.cmd** for the new version. No production queue or database was modified by verification.

Baseline: `baselines/before-add-to-queue-20261007/`, prior executable SHA-256 `0140139EFA41DD88C0E18823F162A674567DF65AD00F19C7B659EC04B2D9A1FC`.

The empty-queue regression also verifies that a later Play next operation preserves earlier explicit additions. Radio refill handles a stopped queue with pending manual entries before starting the new window. This uses the existing refill flow; no live Radio run was performed.

Evidence: `evidence/add-to-queue-collection.png` and `evidence/add-to-queue-search-error.png`. Live native playback at boundaries, external Spotify queue behavior and success confirmation remain manual acceptance checks.

Last.fm's role is unchanged: it supplies similar tracks/artists and artist top tracks for Radio; Spotify resolves and plays those suggestions. Add to queue does not call Last.fm or start Radio.
