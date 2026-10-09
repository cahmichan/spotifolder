# Minimal Spotify Client for Windows: Architecture & Feasibility Review

Review date: **2026-10-07**. Reviewer stance: challenge the plan and find the blockers before writing code.

Evidence labels used throughout:

- **[VERIFIED-DOC]**: confirmed in current Spotify, Last.fm or vendor documentation (sources at the end)
- **[VERIFIED-LOCAL]**: confirmed by an experiment on this machine (see `spikes/webview2-widevine-probe/`)
- **[REPORTED]**: from community and issue-tracker reports, not authoritative
- **[UNVERIFIED]**: my inference; needs a prototype or more checking

---

## 0. TL;DR

- **Verdict: BUILD WITH CHANGES.** Feasibility **7/10** for a single-user personal app.
- **The biggest risk is smaller than expected.** The WebView2 runtime on this machine (v154) **ships and loads the Widevine CDM.** EME reports `com.widevine.alpha` at `SW_SECURE_CRYPTO` (L3), and the CDM produces a license challenge [VERIFIED-LOCAL]. Still unknown: does Spotify's license server accept it, and does playback stay stable? A 2023 report shows tracks auto-skipping inside WebView2 [REPORTED]. Phase 0 must settle this.
- **The plan rests on pre-2026 API assumptions that are no longer true.** Since the **Feb/Mar 2026 Development Mode changes** [VERIFIED-DOC]:
  - `popularity` has been removed from tracks, albums and artists, so one of your scoring terms is gone.
  - `GET /artists/{id}/top-tracks` has been removed, so the "similar artist → top tracks" step cannot use Spotify.
  - All batch metadata endpoints (`GET /tracks?ids=`, `/artists?ids=`, `/albums?ids=`) have been removed. Metadata comes one item at a time.
  - **Search returns at most 10 results** per type (default 5).
  - **Playlist contents are only returned for playlists you own or collaborate on.** Followed and editorial playlists can be played by URI but not listed.
  - Dev Mode requires **Premium on the owner account** and allows **5 users per app**.
  - **Refresh tokens expire 6 months after the original authorization** (since Jul 2026), and refreshing does not reset that clock.
  - Recommendations, related-artists, audio-features and preview URLs have been gone for new apps since Nov 2024.
- **Policy risk is real but bounded.** The Spotify Developer Policy forbids products that "replicate or attempt to replace a core user experience of Spotify". A personal, undistributed, single-user Dev Mode app is the lowest-risk version of this. The realistic worst case is revocation of your Client ID, not account action. **Do not distribute builds.**
- **Main design changes:**
  1. Rust owns auth, the Web API, the cache, the DB and radio. The webview owns only the UI and the SDK.
  2. The **app owns the queue.** Spotify's queue API is append-only.
  3. Radio candidates come from **Last.fm** (`track.getSimilar` and `artist.getSimilar` → `artist.getTopTracks`), with Last.fm listener counts replacing Spotify popularity.
  4. Invalidate with `snapshot_id` and `total`/added_at cursors, not TTLs.
  5. Run a **Radio quality spike in parallel with the playback spike.** Radio is the product's reason to exist, and its quality is the second-biggest unknown.

---

## 1. Feasibility verdict: 7 / 10

**Genuinely straightforward**

- A Tauri 2 shell with a SolidJS UI, keyboard-first navigation and virtualized lists. This is well-trodden ground.
- PKCE OAuth with a loopback redirect. Spotify explicitly supports `http://127.0.0.1` with a dynamic port [VERIFIED-DOC].
- SQLite cache-first startup. A few thousand rows is trivial.
- Search, the library (liked songs, saved albums, your playlists) and player control through the Web API.
- Last.fm similarity data. The API is free for non-commercial use, needs no user auth for `getSimilar`, and allows 5 req/s per IP [VERIFIED-DOC].
- A simple, explainable radio scorer.

**What could block or degrade it**

| Risk | Status |
|---|---|
| Spotify license server rejects WebView2's Widevine L3 (host/VMP checks) | CDM loads locally; real playback **unproven** |
| SDK instability inside WebView2 (auto-skip, device vanishing after sleep or idle) | [REPORTED] 2023 auto-skip in a UWP WebView2 host |
| Dev Mode API cuts making the planned features impossible | **Already happened.** Design must adapt (see §2, §4) |
| Spotify Policy or further Dev Mode tightening revokes your app | Low probability per year; cannot be engineered away |
| Last.fm-driven radio quality is not good enough | Unknown until measured. Cheap to test early |

The score is 7 and not 8–9 because the core feature, standalone DRM playback, depends on two parties you don't control: Spotify's license server and Microsoft's WebView2 runtime updates. Either can break the app without warning. It isn't lower because the local probe shows the hardest technical piece (a working Widevine CDM in WebView2) is present.

---

## 2. Critical assumptions

Each row could invalidate the architecture.

| # | Assumption in the plan | Reality (Oct 2026) | Evidence | Consequence |
|---|---|---|---|---|
| A1 | Web Playback SDK works inside Tauri/WebView2 | The Widevine CDM is bundled with the WebView2 runtime and works at L3. EME + `generateRequest` succeed. A Tauri user reports Widevine "works very well" on Windows. Microsoft's feedback repo still has an open "support Widevine in WebView2" request (Sep 2024), so official support is ambiguous. | [VERIFIED-LOCAL], [REPORTED] | **Must be proven with real audio in Phase 0.** Treat as probable, not certain. |
| A2 | DRM/EME is available | Widevine `SW_SECURE_CRYPTO` yes; `SW_SECURE_DECODE`/`HW_SECURE_ALL` no; PlayReady available. Spotify's web player uses Widevine L3 software crypto [REPORTED], so L3 should be enough. | [VERIFIED-LOCAL] | Fine, *if* Spotify's server accepts the host. |
| A3 | The SDK is available to Dev Mode apps | No 2026 notice restricts the SDK. Spotify staff say it is not deprecated. Docs list Chrome/Firefox/Safari/Edge and require Premium (not mobile-only Premium). | [VERIFIED-DOC] | OK. Note the docs never mention embedded webviews, so you have **no official support** if it breaks. |
| A4 | Premium | Required twice: the app owner needs Premium for Dev Mode (since Mar 9 2026), and the listening user needs Premium for SDK streaming. | [VERIFIED-DOC] | OK for you. `GET /me` no longer returns `product` in Dev Mode, so **detect non-Premium through the SDK's `account_error` event**, not the API. |
| A5 | Dev Mode is roomy enough | 5 users per Client ID; up to 25 Client IDs per account (raised Jul 23 2026); **quota is now a shared per-account budget**, and `QUOTA_EXCEEDED` is a distinct error. Extended quota needs an organization with ≥250k MAU, so it is unavailable to you. | [VERIFIED-DOC]/[REPORTED: vorplabs] | Dev Mode is permanent for this project. Design for it. |
| A6 | Track **popularity** is available for scoring | **Removed** (track, album, artist). `followers` removed from artist. | [VERIFIED-DOC] | Use **Last.fm `listeners`/`playcount`** as the popularity proxy. |
| A7 | Artist top tracks are available for radio candidate generation | **`GET /artists/{id}/top-tracks` removed.** | [VERIFIED-DOC] | Use **Last.fm `artist.getTopTracks`**, then resolve through Spotify search. |
| A8 | Batch metadata fetch | `GET /tracks`, `/albums`, `/artists` (multi-id) **removed**. Single-item GETs remain. | [VERIFIED-DOC] | Every uncached item costs one request. A local cache stops being an optimization and becomes required. |
| A9 | Search is rich enough for Ctrl+K and candidate resolution | **Max 10 results per type** (default 5). | [VERIFIED-DOC] | Ctrl+K: fine (10 per group is plenty for a palette). Resolution: still one call per candidate. |
| A10 | You can view any playlist's tracks | **Only for playlists you own or collaborate on.** `GET /users/{id}/playlists` removed; `GET /me/playlists` remains. | [VERIFIED-DOC] | Followed and editorial playlists become **play/shuffle-only tiles** in the Library. "Playlist Radio" only works on your own playlists. |
| A11 | The library endpoints are as before | Save/remove/contains have been consolidated into `PUT/DELETE /me/library` and `GET /me/library/contains`. `GET /me/tracks`, `/me/albums` and `/me/playlists` are **not** listed as removed. | [VERIFIED-DOC] | Don't use a wrapper crate that lags the changes (rspotify still had an open migration issue). Hand-write ~20 endpoints. |
| A12 | Recommendations / related artists exist | Removed for new apps since Nov 27 2024 (recommendations, related-artists, audio-features, audio-analysis, featured/category playlists, preview URLs). | [VERIFIED-DOC] (Nov 2024 announcement) | This already justifies the external similarity source. |
| A13 | Refresh tokens last indefinitely | **Six-month absolute lifetime** from the original authorization; refreshing does not extend it. | [REPORTED: vorplabs, dated Jun/Jul 2026] | Silent re-auth is impossible. Show a "re-login in N days" hint and handle `invalid_grant` gracefully. |
| A14 | OAuth redirect: `localhost` | **`localhost` is banned.** Use `http://127.0.0.1:PORT/...` or `http://[::1]:PORT/...`; you may omit the port at registration and supply a dynamic port per request. | [VERIFIED-DOC] | Use a loopback listener on an ephemeral port. |
| A15 | Player state can be event-driven | Yes, for the **local** device: the SDK emits `player_state_changed`. For other devices you must call `GET /me/player`. | [VERIFIED-DOC] | No polling while playing locally. Fetch remote state only on focus or a user action. |
| A16 | The app can manage "the queue" through the API | `POST /me/player/queue` only **appends**. There is no remove, reorder or clear. | [VERIFIED-DOC] (no such endpoints exist) | **The app must own the queue** (see §3.4). |
| A17 | The official Spotify app isn't needed | That is the point of the SDK. It registers its own Connect device in the cloud. | Design of the SDK | Verified only by Phase 0 step 8. |
| A18 | Personal use is fine under the policy | The policy prohibits apps that "mimic, replicate or attempt to replace a core user experience of Spotify". It also prohibits "analyz[ing] the Spotify Content … building profiles of users" and transferring data to other services. | [VERIFIED-DOC] | **A gray area.** Keep it single-user and undistributed, and don't scrobble Spotify listens to Last.fm. Enforcement means losing the Client ID, which you can survive. |
| A19 | Audio quality | The SDK streams at web-player quality (AAC), not lossless [UNVERIFIED but highly likely]. | — | Accept or reject now. Lossless would need the official desktop app. |

---

## 3. Architecture review

### 3.1 Component verdicts

| Component | Verdict | Reason |
|---|---|---|
| **Tauri 2** | Keep | Its real advantage here: it uses the system WebView2, which **brings Microsoft's Widevine CDM with it** [VERIFIED-LOCAL]. Electron's stock Chromium has no Widevine; you'd need castLabs' fork plus VMP signing. Tauri is also smaller and starts faster. |
| **Rust** | Keep, with **a bigger role than planned** | Rust should own auth, the HTTP client, a **single request scheduler** (rate-limit/backoff/priority), SQLite, background sync and **the radio engine**. Each of these needs the DB and the network together. Splitting them across IPC adds chatter and duplicate types. |
| **SolidJS + TS** | Keep | Fine-grained reactivity suits a progress bar plus long lists. Use `@tanstack/solid-virtual` for virtualization. Avoid a router library: 5 views fit in a signal. |
| **WebView2** | Keep (it is the DRM provider) | Evergreen runtime updates bring Widevine updates (good) and unannounced behavior changes (bad). Don't use the Fixed Version runtime unless Phase 0 shows it still bundles and loads Widevine [UNVERIFIED]. |
| **Spotify Web API** | Keep, constrained | Assume Dev Mode forever. Wrap ~20 endpoints by hand with serde types where **every** field except IDs is `Option`, because Spotify keeps removing fields. |
| **Web Playback SDK** | Keep, **gated on Phase 0** | It is the only ToS-compliant way to stream without the official client. |
| **SQLite** | Keep: `rusqlite` (bundled), WAL, one writer thread | **Do not use `tauri-plugin-sql`**: it exposes raw SQL to the webview, which enlarges the attack surface and pushes data logic into JS. |
| **Last.fm** | Keep as the **only** v1 similarity source | It is the only source with track-to-track similarity (`track.getSimilar`), artist similarity with match scores, top tracks per artist with listener counts, and simple API-key auth. ToS requires caching similar-artist and chart data for **≥1 week**, which matches the plan [VERIFIED-DOC]. |
| **ListenBrainz** | **Defer** | Useful as a swap-in only if Last.fm quality disappoints. It returns MusicBrainz recording IDs, which still need Spotify resolution. Its **LB Radio** prompt system (`artist:`, `tag:` with easy/medium/hard modes) is close to your radio concept and worth evaluating as an alternative candidate source later. Endpoint details are [UNVERIFIED]. |

### 3.2 Process and responsibility split

```
┌──────────────────────── WebView2 (SolidJS) ────────────────────────┐
│ Views: Search · Library · Radio · Queue · Now Playing               │
│ Keyboard dispatcher                                                  │
│ Spotify Web Playback SDK  ── getOAuthToken() → invoke('access_token')│
│   emits player_state_changed → forwarded to Rust (track-end, skips) │
└──────────────▲───────────────────────────────┬──────────────────────┘
       typed events (Tauri emit)        typed commands (invoke)
┌──────────────┴───────────────────────────────▼──────────────────────┐
│ Rust core                                                            │
│  auth      PKCE + loopback, refresh, Credential Manager               │
│  api       reqwest client + ONE scheduler (priority, 429/Retry-After) │
│  db        rusqlite, migrations via PRAGMA user_version              │
│  sync      library/playlists: snapshot_id / total / added_at cursors │
│  queue     app-owned queue, history logging (play_event)             │
│  radio     lastfm client, resolver, scorer, sequencer                │
│  win       window state, (later) SMTC / tray                         │
└──────────────────────────────────────────────────────────────────────┘
```

Changes to your proposed module list:

- Merge `cache/` into `db/`. The cache *is* the DB, and a separate CacheService adds nothing.
- Drop `HistoryService` and `SettingsService` as "services". Each is three functions in `db/`.
- Make `PlaybackService` the **queue** module in Rust. Frontend `spotify/` contains only the SDK wrapper.
- Frontend `radio/` holds the UI only. The engine lives in Rust.
- **One SimilarityProvider trait with one implementation (Last.fm).** Don't write the ListenBrainz implementation until you have evidence you need it. The trait boundary is just these functions: `similar_tracks`, `similar_artists`, `top_tracks`.

### 3.3 Frontend ↔ Rust contract

Keep it small: about 15 commands and 5 events.

- Commands: `login`, `logout`, `access_token`, `search(q)`, `library_snapshot()`, `playlist(id)`, `play(ctx)`, `queue_get/set/insert/remove`, `radio_start(seed, adventurousness)`, `like(id, bool)`, `settings_get/set`.
- Events (Rust → UI): `library_updated{kinds}`, `queue_changed`, `radio_status`, `auth_state`, `rate_limited{until}`.
- Forward SDK → Rust: `player_state` (debounced; only fields needed for history and track-end detection).

### 3.4 Queue ownership (a correction to the plan)

The Web API can append to Spotify's queue but cannot read-modify-write it. Radio needs to insert, remove and replenish.

**Design:** Rust holds the authoritative upcoming list. Playback is started with `PUT /me/player/play?device_id=…` and `{"uris":[current, next1 … nextK]}`, where K is about 10. Spotify then handles track transitions gaplessly with no app involvement. Whenever the local queue changes (radio refill, user edit), re-issue `play` with the new window at an `offset` equal to the current track, plus `position_ms`. That costs one API call per edit, not per track.

**External takeover:** if `player_state_changed` reports a track not in the window, the user controlled playback from another client. In that case drop radio mode and show what's playing.

### 3.5 Shortcut review

| Key | Issue | Recommendation |
|---|---|---|
| Space | Conflicts with buttons and text inputs | Handle only when focus isn't in an `input`/`textarea`; call `preventDefault` so buttons don't double-fire |
| Ctrl+←/→ | Word-jump in text inputs | Skip when an input is focused, or use Alt+←/→ (Alt+← is the WebView "back" accelerator, so disable navigation anyway) |
| Ctrl+↑/↓ | None material | OK |
| Ctrl+K, Ctrl+L, Ctrl+Q | No address bar, so these are free | OK |
| WebView defaults | Ctrl+R reload, Ctrl+P print, Ctrl+F find, F5, F12, Ctrl+Shift+I, Alt+← | Disable browser accelerator keys and devtools in release builds; verify in Phase 1 that `preventDefault` or the WebView2 setting suppresses each |
| Media keys | Not delivered to the page unless focused | See §6 Windows / Phase 0 step 13 |

---

## 4. Radio-system review

### 4.1 Is "similar artists + Spotify resolution + local scoring" enough?

**Mostly yes, with two upgrades.**

1. **Use track-level similarity, not only artist-level.** Last.fm `track.getSimilar` returns tracks with a `match` score derived from co-listening. That fixes "artist-level too coarse" for any reasonably known seed. Use artist-level (`artist.getSimilar` → `artist.getTopTracks`) to widen the pool and as the fallback.
2. **Replace Spotify popularity with Last.fm listeners.** Both `getSimilar` and `getTopTracks` responses include `playcount`/`listeners`, so this costs no extra requests.

### 4.2 Weaknesses and the simplest fix for each

| Weakness | Simplest solution |
|---|---|
| Artist-level too coarse | Track-level `getSimilar` first; artist-level only to fill the pool to ~60 candidates |
| Spotify search ambiguity | Query `track:"T" artist:"A"`, type=track, limit=5. Accept only if normalized primary-artist name **and** normalized title match. Cache the result, including "unresolved" (30-day TTL). |
| Artist name collisions (e.g. two bands called "Nirvana") | Resolve the artist once (`type=artist`), then require candidate tracks to carry that artist ID. With `popularity`/`followers` gone, use Spotify's own rank order as the tie-breaker and store a low `confidence` when there's more than one exact name match |
| Remasters, live versions, duplicates | Normalize titles: lowercase, strip `- Remaster(ed) YYYY`, `(Live…)`, `- Radio Edit`, `(feat. …)`, punctuation. Dedupe key = **ISRC** (`external_ids` restored in Mar 2026) else `(artist_id, norm_title)`. Reject titles matching `live|karaoke|tribute|instrumental|cover` unless the seed matches too |
| Popularity bias | The Familiar↔Adventurous slider inverts the listener-count term (below). Sample with weights instead of sorting |
| Echo chambers and loops | (a) Hard diversity rules in the sequencer. (b) Rolling seeds come from recently **completed** tracks, but **≥50% of each refill always comes from the original seed** so the station can't drift away. (c) Session-level "seen" set |
| Sparse metadata and obscure seeds | If `track.getSimilar` returns <10 items, fall back to artist-level. If Last.fm doesn't know the artist, show "not enough data to build a station" and play the artist's albums. **Don't build a second provider for the edge case.** |
| Last.fm quality varies (scrobble noise, tag spam) | Ignore tags in v1 (drop the plan's 10% tag term: noisy, and it costs extra calls). `match` already encodes co-listening |
| Cold start (no history) | The algorithm needs no history; personalization terms are zero until data exists. For "Familiar", inject **liked tracks by candidate artists** from the local library (zero API cost) |
| API cost | Resolve only the **top ~30 scored candidates** per refill, never the whole pool. Expect 10–30 Spotify search calls per refill when the cache is cold, and close to 0 once warm |

### 4.3 Scorer (v1)

The whole engine is about 40 lines. Weights are tunable constants. `a` is adventurousness in [0,1].

```text
for each candidate c:
  sim     = c.track_match                      # from track.getSimilar, in [0,1]
          or c.artist_match * 0.9^(c.rank)     # from artist.getSimilar → getTopTracks rank
  pop     = log10(c.listeners+1) / log10(max_listeners_in_pool+1)       # [0,1]
  known   = 1 if user has liked or completed ≥2 tracks by c.artist else 0
  unheard = 1 if c.track never in play_event else 0

  score = 0.55*sim
        + 0.20*((1-a)*pop   + a*(1-pop))
        + 0.25*((1-a)*known + a*unheard)

  # multiplicative penalties (v2: personalization)
  if played in last 3 days or already in session: drop
  score *= 0.4 ^ early_skips(track, 90d)       # skip <30s
  score *= 0.8 ^ early_skips(artist, 30d)
  if c.resolution_confidence < 0.8: score *= 0.5

sequence (weighted sampling, temperature T = 0.5 + a):
  pick c with P ∝ exp(score / T)
  reject if same artist in last 4 picks, artist already ×2 in last 20,
         or same album as previous pick
```

The slider (`a`) also sets candidate generation:

- How many similar artists to expand: `10 + 30a`.
- The minimum `match`: `0.3 − 0.25a`.
- Whether second-degree artists are added (`a > 0.6`, with `match = m1·m2`).

v1 ships **without** the penalty block. v2 adds it, but only if v1's skip-rate data shows a problem.

**Quality metric (define it now):** early-skip rate, the share of radio tracks skipped before 30 s. Target **<25%**. Compare v1 and v2 by this number, not by feel.

---

## 5. Failure modes

| Rank | Failure | Probability | Impact | Detection | Mitigation |
|---|---|---|---|---|---|
| **Critical** | Spotify license server rejects WebView2's Widevine. The SDK reaches `ready`, then `playback_error`, silence, or skipping through tracks | Low–Medium (~20%, lowered by the local probe) | Kills the standalone goal | Phase 0 steps 4–6 | Fallbacks in §6.4 |
| **Critical** | Spotify revokes the Client ID or tightens Dev Mode again (policy "replicate core UX", or a new restriction) | Low per year | App stops working | 401/403 `invalid_client` on token refresh or requests | Single user, no distribution, no scrobbling. Keep the API layer thin so new cuts are cheap to absorb |
| **High** (already happened) | Planned data no longer exists (popularity, top-tracks, batch, followed-playlist contents) | Certain | Features as written can't be built | n/a | Redesigned in §4 and the §7 MVP |
| **High** | SDK device disappears after sleep, network loss or long idle; commands return 404 "Device not found" | High | Play button "does nothing" | 404 on player calls; SDK `not_ready` | On `not_ready`/404: `player.connect()` → wait for `ready` → re-issue `play` with transfer. Run the recovery on resume from sleep (WebView2 visibility/online events) |
| **High** | Playback stops or events stall when the window is minimized or hidden to tray (WebView2 throttling) | Medium | Breaks "play while minimized" | Phase 0 step 9 | Pages playing audio are normally exempt from freezing [UNVERIFIED for WebView2]. Otherwise keep the controller visible but minimize the window instead of hiding it |
| **High** | Rate limits (shared per-account budget) during first library sync or radio resolution | Medium | 429 storms, stalled UI | Count 429/`QUOTA_EXCEEDED` in a debug panel | One scheduler: concurrency 3, honor `Retry-After`, priority user > playback > radio > sync. Sync with `snapshot_id` |
| **High** | Refresh token hits its 6-month absolute lifetime | Certain every 6 months | Logged out | `invalid_grant` | Store the original auth date; warn from day 170; one-click re-login. Never wipe the cache on logout-for-reauth |
| **Medium** | Wrong Spotify track resolved (cover, live, wrong artist) | Medium | Bad radio quality | Log confidence; sample-check in the radio spike | Rules in §4.2; resolution cache with manual "wrong track" invalidation |
| **Medium** | Last.fm outage, policy change, or API deprecation | Low–Medium | Radio degrades | HTTP errors | ≥1-week cache (required by their ToS). Provider trait allows a swap |
| **Medium** | WebView2 evergreen update breaks EME or SDK behavior | Low per update | Sudden breakage | Startup self-check: `requestMediaKeySystemAccess` → a clear error UI | Show a clear error and keep the Spotify Connect fallback |
| **Medium** | Local queue and Spotify's actual state drift apart | Medium | Wrong "up next" | Track ID in `player_state_changed` not in the window | §3.4 takeover rule |
| **Medium** | Autoplay policy blocks first audio without a user gesture | Medium | First Play silent | Phase 0 step 10 | `player.activateElement()` on the first keypress or click; or the WebView2 arg `--autoplay-policy=no-user-gesture-required` via Tauri `additionalBrowserArgs` (overrides Tauri's default args, so copy those) |
| **Low** | XSS through playlist names or descriptions (descriptions contain HTML entities) | Low | Token theft via IPC | Code review | Solid text bindings only; never `innerHTML`; decode entities to text |
| **Low** | Artwork memory growth in long lists | Medium | RAM bloat | Memory budget in §10 | Virtualize lists; request the 64/300 px image variants; `loading="lazy"` |
| **Low** | Media keys or overlay not integrated | Medium | Polish gap | Phase 0 step 13 | §6.5 |

---

## 6. Phase 0 feasibility spike

**Question:** "Can Tauri 2 + WebView2 + the Web Playback SDK behave as a standalone Spotify player on Windows, with the official app not running?"

### 6.1 Already done (Step 0, this review)

`spikes/webview2-widevine-probe/` [VERIFIED-LOCAL], on WebView2 154.0.4258.53, Windows 11 x64:

- Widevine L3 (`SW_SECURE_CRYPTO`) is supported.
- The CDM instantiates and emits a license-request message.

### 6.2 Spike build

Plain TypeScript, no Solid. Rust only for OAuth and token storage. One window. Budget: **1–2 evenings.**

**Setup:**

- Spotify app in Dev Mode, owned by your Premium account.
- Redirect URI `http://127.0.0.1/callback`, with the port supplied dynamically.
- Scopes: `streaming user-read-email user-read-private user-read-playback-state user-modify-playback-state user-library-read playlist-read-private playlist-read-collaborative`.

**Steps** (record each pass/fail in `spikes/phase0-results.md`):

| # | Step | Pass criterion |
|---|---|---|
| 1 | PKCE login: Rust binds `127.0.0.1:0`, opens the **system browser**, validates `state`, exchanges the code | Tokens obtained; refresh token stored in Windows Credential Manager (`keyring` crate); visible in `cmdkey /list` |
| 2 | Refresh flow | New access token obtained using the stored refresh token after an app restart |
| 3 | Load SDK (`https://sdk.scdn.co/spotify-player.js`) with the production CSP | `ready` with `device_id` within **5 s**; **zero** CSP violations in the console |
| 4 | `PUT /me/player` transfer to `device_id`, then `PUT /me/player/play` with a track URI | **Audible** audio within **2 s** of the command |
| 5 | Play a 3-track `uris` list through to the end, untouched | All 3 play **in full**, no auto-skips (the 2023 WebView2 symptom), no `playback_error` |
| 6 | SDK `pause`, `resume`, `seek(60000)`, `nextTrack`, `previousTrack`, `setVolume(0.3)` | Each takes effect in under 500 ms and each emits `player_state_changed` |
| 7 | Device visibility | The app device shows in the phone app's device picker; transferring from the phone to it works |
| 8 | **Standalone:** quit Spotify Desktop (check Task Manager for no `Spotify.exe`), reboot, repeat 3–6 | All pass |
| 9 | Minimize for 15 min, then hide the window (`window.hide()`) for 15 min, crossing ≥2 track boundaries | Audio uninterrupted; state events still arrive (or resume on show with correct state) |
| 10 | Cold launch → first Play triggered by a keypress | Audio plays; note whether `activateElement` or the autoplay flag was needed |
| 11 | Leave playing for **>60 min** (access token expiry) | SDK calls `getOAuthToken` again; playback continues without interruption |
| 12 | Sleep the PC for 5 min, resume; then disable Wi-Fi for 30 s | App recovers to a playable state within 10 s of reconnection (automatic, or with the reconnect routine) |
| 13 | Press hardware media keys; open the Windows volume flyout | Record whether the media overlay appears and whether keys work **without** any custom code |
| 14 | **Release build** (`tauri build`, origin `http://tauri.localhost`), not just `tauri dev` (`http://localhost:1420`) | Steps 3–6 pass in the release build. Origin and secure-context differences can break EME |
| 15 | Measurements | Record: cold start → `ready`; Play → first `player_state_changed` with `paused=false, position>0`; total working set of all `msedgewebview2.exe` processes owned by the app during playback |

### 6.3 Verdict rules

- **PASS:** steps 1–8, 11 and 14 all pass, plus 9 and 12 with at most a recoverable glitch. → Proceed with the architecture.
- **CONDITIONAL:** 9 or 12 fail with no fix → proceed, but drop "hide to tray while playing" from scope and add a reconnect watchdog.
- **FAIL:** 4, 5 or 14 fail (no audio, persistent skipping, license errors) → go to §6.4. **Do not build the UI first.**

### 6.4 Fallback architectures, in preference order

1. **Electron + castLabs ECS (Widevine-enabled Electron fork) + VMP signing** through castLabs EVS. Same SDK and same web UI; the Rust core becomes a sidecar or N-API module, or is rewritten in TS. You lose most of the size and memory advantage (similar to Spotify Desktop's footprint); you keep standalone playback. Community reports show the SDK working with it [REPORTED].
2. **Spotify Connect remote control.** Keep Tauri, drop the SDK, and control the official Spotify Desktop app (launched minimized) via the Web API. 100% reliable and ToS-clean, but the official app must run, and you'd still pay its memory cost. Radio, search and library are unchanged.
3. **librespot (Rust, reverse-engineered).** Truly native and tiny. **Not recommended:** it violates Spotify's ToS (account risk), and it is breaking as of now (Sep 29 2026 `login5` 503 errors; ongoing audio-key failures through 2026) [REPORTED].

### 6.5 Radio quality spike (run in parallel, Phase 0b)

This is a CLI binary in the same Rust workspace, later reused as `radio/`.

- **Input:** 10 seeds you know well (mixed genres, including 2 obscure artists).
- **Process:** Last.fm candidates → Spotify search resolution → v1 scorer → print 25-track stations at `a = 0.2` and `a = 0.8`.

**Pass criteria:**

- ≥85% of top-30 candidates resolve with high confidence.
- 0 duplicate songs (remaster/live) per station.
- Spotify API calls per 25-track station, cold cache, under 60.
- Your own judgment: "≥ 15/25 tracks I'd keep" on 8 of 10 seeds.

If this fails, fix the radio before investing in UI. Evaluate ListenBrainz LB Radio as the alternative source.

---

## 7. MVP (V1) boundary

**IN**

- Login and logout (PKCE, Credential Manager), the re-auth warning, and Premium detection through the SDK.
- Now Playing bar: artwork, title, artist, progress/seek, play/pause, next/prev, volume, shuffle, repeat.
- **App-owned** queue view: reorder, remove, play next.
- Ctrl+K search over tracks, artists, albums and playlists (10 each), with arrow keys and Enter (play) / Shift+Enter (queue).
- Library:
  - **Your playlists:** owned/collaborative ones with full track lists; followed ones as play/shuffle-only tiles.
  - Liked Songs.
  - Saved Albums.
  - Album view.
  - Artist view (name, albums via `GET /artists/{id}/albums`, "Start radio").
- Radio: **Track Radio and Artist Radio**, with the Familiar↔Adventurous slider (it's one number in the scorer, so it costs almost nothing).
- Like/unlike the current track (`PUT/DELETE /me/library`).
- `play_event` logging **from the first playable build**, so personalization later has data.
- Keyboard shortcuts per §3.5; window size and position persistence.
- Media keys: only if they work for free in Phase 0. Otherwise implement them in Phase 5.

**OUT of V1**

- Playlist editing
- Followed-artists page
- Album, Playlist, Deep-Cuts and other radio modes
- Tags
- ListenBrainz
- Personalization penalties (v2)
- Tray, start-with-Windows and auto-update
- Notifications
- Lyrics
- Podcasts and audiobooks
- Device picker (beyond "Playing on X — Transfer here")
- Multiple accounts
- Theming and a settings UI beyond about 3 toggles
- Scrobbling (also a policy risk)
- Cross-platform support

---

## 8. Revised implementation sequence

| Phase | Content | Exit criterion |
|---|---|---|
| **0a** Playback spike | §6.2 | §6.3 PASS |
| **0b** Radio spike (parallel) | §6.5 CLI | §6.5 pass |
| **1** Core | Rust: auth, API client + scheduler, DB + migrations, queue module, `play_event` logging. UI: shell, Now Playing, queue view, shortcuts. **Startup timing instrumentation from day 1** | Plays and queues; startup is measured automatically |
| **2** Library + Search | Cache-first library (schema §9), background sync with `snapshot_id`/cursors, Ctrl+K search. Library comes first because it validates the startup budget | §10 budgets met with a real library |
| **3** Radio v1 | Port the 0b engine; rolling refill when <5 upcoming; slider | Early-skip rate measured over ≥10 sessions |
| **4** Radio v2 (only if data justifies it) | Skip penalties, recency filter tuning, liked-artist injection | Skip rate improves vs v1 on comparable sessions; otherwise revert |
| **5** Windows polish | Media keys/SMTC (if not free), tray, minimize-to-tray (if 0a step 9 passed) | — |
| **6** Perf pass | Profile **only** what the continuous measurements flagged | — |

Ordering changes and why:

- The radio spike runs first, in parallel, because radio is the product.
- Event logging moves into Phase 1, because personalization needs history to exist.
- Library goes before Search, because the library path carries the startup claim.
- Performance is measured continuously, not left until the end.

---

## 9. Data model (minimum viable)

Your proposed list, challenged:

- **Dropped:** `radio_candidates` (in-memory per session), the generic `api_cache` (replaced by purpose-specific tables), a `liked` column on events (derived from `library_item`) and a separate `albums`-for-tracks table (album fields are stored on `track`).
- **Kept:** a small `album` table, for Saved Albums only.

```sql
PRAGMA journal_mode = WAL;  PRAGMA synchronous = NORMAL;  PRAGMA foreign_keys = ON;
-- migrations: PRAGMA user_version

CREATE TABLE track (
  id TEXT PRIMARY KEY,               -- Spotify ID
  name TEXT NOT NULL,
  norm_title TEXT NOT NULL,          -- for dedupe/resolution
  artists_display TEXT NOT NULL,     -- "A, B"
  primary_artist_id TEXT NOT NULL,
  album_id TEXT, album_name TEXT, image_url TEXT,
  duration_ms INTEGER, isrc TEXT,
  fetched_at INTEGER NOT NULL
);
CREATE INDEX track_isrc ON track(isrc);
CREATE INDEX track_artist_title ON track(primary_artist_id, norm_title);

CREATE TABLE artist (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, norm_name TEXT NOT NULL,
  image_url TEXT, fetched_at INTEGER NOT NULL
);

CREATE TABLE album (                 -- saved albums only
  id TEXT PRIMARY KEY, name TEXT NOT NULL, artists_display TEXT NOT NULL,
  image_url TEXT, release_year INTEGER, fetched_at INTEGER NOT NULL
);

CREATE TABLE playlist (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, owner_name TEXT,
  image_url TEXT, snapshot_id TEXT NOT NULL, item_count INTEGER,
  items_readable INTEGER NOT NULL,   -- 1 if owned/collaborative (API restriction)
  items_snapshot_id TEXT,            -- snapshot whose items we have cached
  sort_order INTEGER NOT NULL
);

CREATE TABLE playlist_item (
  playlist_id TEXT NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
  position INTEGER NOT NULL, track_id TEXT NOT NULL, added_at INTEGER,
  PRIMARY KEY (playlist_id, position)
);

CREATE TABLE library_item (          -- liked songs, saved albums
  kind TEXT NOT NULL CHECK (kind IN ('track','album')),
  id TEXT NOT NULL, added_at INTEGER NOT NULL,
  PRIMARY KEY (kind, id)
);
CREATE INDEX library_recent ON library_item(kind, added_at DESC);

CREATE TABLE play_event (
  id INTEGER PRIMARY KEY,
  track_id TEXT NOT NULL, artist_id TEXT NOT NULL,
  started_at INTEGER NOT NULL, played_ms INTEGER NOT NULL, duration_ms INTEGER NOT NULL,
  end_reason TEXT NOT NULL CHECK (end_reason IN ('completed','skipped','stopped')),
  source TEXT NOT NULL,              -- radio|playlist|album|search|library|external
  radio_session_id INTEGER REFERENCES radio_session(id)
);
CREATE INDEX play_track ON play_event(track_id, started_at);
CREATE INDEX play_artist ON play_event(artist_id, started_at);

CREATE TABLE radio_session (
  id INTEGER PRIMARY KEY, seed_kind TEXT NOT NULL, seed_id TEXT NOT NULL,
  adventurousness REAL NOT NULL, started_at INTEGER NOT NULL
);

CREATE TABLE similarity_cache (      -- Last.fm responses (ToS: cache ≥ 1 week)
  provider TEXT NOT NULL, kind TEXT NOT NULL,   -- similar_track|similar_artist|top_tracks
  key TEXT NOT NULL,                            -- normalized "artist|title" or "artist"
  payload TEXT NOT NULL,                        -- JSON, trimmed to fields we use
  fetched_at INTEGER NOT NULL,
  PRIMARY KEY (provider, kind, key)
);

CREATE TABLE resolution (            -- external name → Spotify ID
  key TEXT PRIMARY KEY,              -- "t|norm_artist|norm_title" or "a|norm_artist"
  spotify_id TEXT,                   -- NULL = known-unresolvable
  confidence REAL NOT NULL, resolved_at INTEGER NOT NULL
);

CREATE TABLE sync_state (            -- per-resource cursors
  resource TEXT PRIMARY KEY,         -- liked_tracks|saved_albums|playlists
  cursor TEXT, total INTEGER, synced_at INTEGER NOT NULL
);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

Signals are derived from this data, so no extra tables are needed:

| Signal | Query |
|---|---|
| Like | `library_item` |
| Added to playlist | `playlist_item` on owned playlists |
| Replay | `COUNT(play_event)` |
| Early skip | `end_reason='skipped' AND played_ms<30000` |
| Late skip | `skipped AND played_ms/duration_ms>0.7` |

**Retention:** keep `play_event` forever (tiny). Prune `similarity_cache` older than 90 days, and unresolved `resolution` rows older than 30 days.

### Invalidation (replacing pure TTLs)

| Data | Mechanism |
|---|---|
| Playlist list | `GET /me/playlists` on launch and on window focus (≥10 min apart). Compare each `snapshot_id`. |
| Playlist contents | Refetch **only** when `snapshot_id` ≠ `items_snapshot_id`, and only when the playlist is opened or played (lazy). |
| Liked Songs | Page from newest (`added_at` desc) until hitting a known ID, which captures additions cheaply. If server `total` ≠ local count after that, schedule a full resync to catch removals (daily at most). |
| Saved albums | Same as Liked Songs. |
| Track/artist/album metadata | Effectively immutable; no TTL. Refresh only when fetched for display and older than 90 days. |
| Similarity | 30-day TTL (ToS minimum is 7). |
| Resolution | Resolved: no TTL (re-resolve on playback 404/unavailable). Unresolved: 30 days. |
| Player state | SDK events only. `GET /me/player` only on window focus or when the SDK isn't the active device. |
| Own writes (like, queue) | Optimistic local update, then the API call; roll back on failure. |

---

## 10. Performance plan

Reference machine: your PC. Warm start means the second launch within 10 minutes.

| Metric | Budget | How to measure |
|---|---|---|
| Process start → first shell paint | **≤ 300 ms warm / ≤ 800 ms cold** | Rust records `Instant` at `main()`; the frontend sends `performance.now()` from first `requestAnimationFrame` after mount plus `performance.timeOrigin`; log the deltas to `perf.log` |
| Start → cached library visible | **≤ 500 ms warm / ≤ 1.2 s cold** | Same mechanism: mark when the library view renders its first rows |
| Start → interactive (shortcuts work) | ≤ 600 ms warm | Mark when the keyboard dispatcher is attached and the first data is rendered |
| Start → SDK `ready` (non-blocking) | ≤ 3 s | SDK `ready` timestamp |
| Play command → playing | **p50 ≤ 800 ms, p95 ≤ 2 s** (device active) | Command time → first `player_state_changed` with `paused=false && position>0` |
| Search keystroke → results | p50 ≤ 350 ms (network); debounce 120 ms; cancel stale requests | Timestamp in the frontend |
| Library list scroll (5k tracks) | No frame > 16 ms during flick scroll | DevTools performance trace (dev build) |
| SQLite: library snapshot query | ≤ 20 ms for 10k tracks | `tracing` spans around queries |
| Memory, playing, window visible | **≤ 250 MB total working set** (all `msedgewebview2` children + app exe) | PowerShell: sum `WorkingSet64` of processes whose command line contains the app's WebView2 user-data folder |
| Memory, idle 30 min | ≤ 200 MB | Same |
| CPU, paused, minimized | ≈ 0% (avg < 0.2% over 5 min) | `Get-Counter '\Process(*)\% Processor Time'` or Process Explorer |
| CPU, playing | avg < 2% of one core | Same |
| Network, paused | **0 requests/min** | Request counter in the Rust scheduler, shown in a debug overlay |
| Network, playing | ≤ 2 requests/min (excluding user actions) | Same |
| Cache hit, library on launch | 100% (render purely from DB) | Scheduler counters |
| Cache hit, radio refill after 2 weeks of use | similarity ≥ 70%, resolution ≥ 50% | Counters per refill in the radio log |

Why 250 MB and not "tiny": WebView2 runs a browser process, a GPU process, a network process, a renderer, a **separate renderer for the cross-origin SDK iframe** (site isolation) and a **CDM utility process**. Below about 150 MB is unrealistic with DRM playback. Spotify Desktop typically uses several hundred MB, so 250 MB is still a clear win. Measure in Phase 0 before you promise anything.

Example memory measurement command (adjust the folder name):

```powershell
Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*com.yourapp.spotifolder*' -or $_.Name -eq 'spotifolder.exe' } | ForEach-Object { (Get-Process -Id $_.ProcessId).WorkingSet64 } | Measure-Object -Sum | ForEach-Object { '{0:N0} MB' -f ($_.Sum/1MB) }
```

---

## 11. Security review (proportionate)

| Area | Recommendation |
|---|---|
| **Token storage** | **Refresh token → Windows Credential Manager** via the `keyring` crate. It is DPAPI-protected per user and fits within the 2.5 KB credential blob limit. **Access token → Rust memory only**, handed to JS solely through `access_token()` for the SDK's `getOAuthToken`. Not Stronghold (heavy, and being phased out), not self-encrypted files (the key-management problem just moves), and never SQLite or localStorage. |
| **OAuth** | PKCE S256 with a 64-byte verifier from the OS CSPRNG, plus a random `state` checked before exchange. Use the **system browser**, not a webview: RFC 8252, and it keeps Spotify credentials out of your process. Use a loopback listener on `127.0.0.1` only (not `0.0.0.0`) with an ephemeral port; accept exactly one valid callback, then close, with a 5-min timeout. Prefer loopback over a custom URI scheme: no registry registration, and no scheme hijacking by other apps. Persist the new refresh token if Spotify rotates it on refresh. |
| **Client secret** | None. PKCE needs only the client ID, which is not a secret. |
| **Tauri command surface** | Grant capabilities only for your own ~15 commands. **Don't expose** the `fs`, `shell`, `http` or `sql` plugins to the webview. Commands take IDs and enums, never paths or arbitrary URLs. Disable `withGlobalTauri`. |
| **Remote script trust** | The SDK is remote JS (`sdk.scdn.co`) running in the IPC-enabled window. That is unavoidable with the SDK. The minimal command surface limits what a compromised script could do: it already receives the access token by design, and it gets nothing else. Acceptable for personal use. |
| **CSP** | `default-src 'self'; script-src 'self' https://sdk.scdn.co; frame-src https://sdk.scdn.co; img-src 'self' https://i.scdn.co https://*.scdn.co https://*.spotifycdn.com data:; connect-src 'self' ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'`. Tighten or extend from the **observed violations in Phase 0 step 3**. Web API and Last.fm calls happen in Rust, so the webview needs no `api.spotify.com` access. |
| **Navigation** | Block all top-level navigation away from the app origin (Tauri `on_navigation`). Open external links only through the opener, restricted to `https://open.spotify.com/`. Block new windows. |
| **XSS** | Render all Spotify and Last.fm strings as text. Playlist descriptions contain HTML entities and sometimes `<a>` tags: decode them to text and never use `innerHTML`. |
| **Release build** | Devtools and browser accelerator keys disabled; context menu disabled. |
| **Last.fm API key** | Low sensitivity (read-only, rate-limited). Embedding it in the binary is fine for a personal app; don't publish it in a public repo. Not needed: the shared secret, which is only for scrobbling. |
| **SQLite** | In `%APPDATA%\<app>\`, per-user ACLs by default. It holds listening history (personal, not secret). No secrets in it. |
| **Logging** | Never log tokens, auth codes or full callback URLs. Redact `Authorization` headers. |

Explicitly not needed: code signing for personal use (SmartScreen warnings only affect distribution), certificate pinning, encrypting the database, or sandboxing beyond WebView2's defaults.

---

## 12. Unknowns: documentation vs experiment

**Resolved from documentation (this review)**

- Premium requirements (owner + listener)
- Dev Mode: 5 users, shared quota, 25 Client IDs
- The full list of removed endpoints and fields; search limit of 10
- Playlist-items ownership restriction
- Redirect URI rules
- Refresh token lifetime
- Last.fm ToS (rate limit, 1-week cache, non-commercial)
- Policy clauses relevant to this app
- SDK not deprecated; Safari and mobile support limitations

**Resolved by local experiment**

- WebView2 v154 bundles and loads Widevine L3; EME secure context OK on a `*.localhost` virtual host.

**Require a prototype (Phase 0 / 0b)**

1. Spotify license acceptance and **sustained** playback in WebView2 (dev **and** release origins)
2. The auto-skip bug, which was reported in 2023
3. Behavior while minimized or hidden; recovery after sleep and network loss
4. Autoplay gesture requirements
5. Whether SMTC / media keys / the volume-flyout overlay come for free
6. Actual memory and startup numbers
7. Actual rate-limit thresholds (Spotify doesn't publish them) under library sync and radio resolution
8. Last.fm-based radio quality and Spotify resolution accuracy
9. Whether the WebView2 Fixed Version runtime includes the Widevine CDM (only matters if you ever want to pin the runtime)

**Only observable over time**

- WebView2 runtime regressions
- Further Spotify Dev Mode changes
- Enforcement of the policy

---

## 13. Final recommendation: **BUILD WITH CHANGES**

The core architecture is the right one for a lightweight, ToS-compliant, standalone Windows player: Tauri 2 + WebView2 + Web Playback SDK + Rust + SQLite + Last.fm. It is also the only lightweight option. Electron needs a DRM fork, librespot breaks the ToS, and Connect control needs the official app running.

The changes are about the **2026 API reality** and **where logic lives**, not the stack.

1. **Run Phase 0a (playback) and 0b (radio quality) before any UI work**, with the pass/fail gates in §6. If 0a fails, switch to Electron + castLabs, or to Connect control of the official app.
2. **Rust owns the logic:** auth, Web API (hand-written, Option-heavy types), one prioritized rate-limit-aware scheduler, SQLite, sync and the radio engine. The webview owns the views and the SDK.
3. **The app owns the queue.** Spotify gets a `uris` window that is re-issued only on edits.
4. **Radio = Last.fm track-similarity first, artist-similarity second, Last.fm listeners as popularity**, plus strict Spotify resolution with ISRC/normalized-title dedupe, the three-term scorer and the diversity-constrained weighted sampler (§4.3). Personalization only after the skip-rate data says it helps.
5. **Invalidate with `snapshot_id` and cursors**, not TTLs. Render the library from SQLite before any network call.
6. **Accept the Dev Mode limits as permanent:**
   - Followed playlists are play-only.
   - Search returns 10 per type.
   - There is no popularity data.
   - You must re-login every 6 months.
   - Use it only yourself; don't distribute.
7. **Measure performance from Phase 1**, against the §10 budgets (honest target: ≤250 MB while playing).

Sequence: **0a ∥ 0b → 1 Core → 2 Library + Search → 3 Radio v1 → 4 Radio v2 (if justified) → 5 Windows polish → 6 targeted perf pass.**

---

## Sources

- [Spotify: February 2026 Web API Dev Mode Changes – Migration Guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide)
- [Spotify: Update on Developer Access and Platform Security (2026-02-06)](https://developer.spotify.com/blog/2026-02-06-update-on-developer-access-and-platform-security)
- [TechCrunch: Spotify changes developer mode API to require Premium, limits test users](https://techcrunch.com/2026/02/06/spotify-changes-developer-mode-api-to-require-premium-accounts-limits-test-users/)
- [rspotify issue #550: Spotify Web API changes (February 2026)](https://github.com/ramsayleung/rspotify/issues/550)
- [Vorp Labs: Spotify API changes 2026 (refresh-token lifetime, Jul 23 quota change)](https://vorplabs.com/agent-tools/spotify-api-changes)
- [Spotify: Redirect URIs](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri)
- [Spotify: Rate limits](https://developer.spotify.com/documentation/web-api/concepts/rate-limits)
- [Spotify: Web Playback SDK](https://developer.spotify.com/documentation/web-playback-sdk)
- [Spotify Developer Policy](https://developer.spotify.com/policy)
- [Spotify Community: "Web Playback Deprecated?" thread](https://community.spotify.com/t5/Spotify-for-Developers/Web-Playback-Deprecated/td-p/7029524)
- [WebView2Feedback #4828: Support Widevine DRM in WebView2](https://github.com/MicrosoftEdge/WebView2Feedback/issues/4828)
- [WebView2Feedback #3484: Spotify audio playback skips in WebView2](https://github.com/MicrosoftEdge/WebView2Feedback/issues/3484)
- [Tauri #7400: Can't play DRM on macOS (Windows reported working)](https://github.com/tauri-apps/tauri/issues/7400)
- [Spotify Web Playback SDK feat. Electron / castLabs Widevine](https://alexanderallen.medium.com/castlabs-widevine-cdm-ea369bb5623b)
- [librespot issues (2026 login5 / audio-key failures)](https://github.com/librespot-org/librespot/issues)
- [Last.fm API: track.getSimilar](https://www.last.fm/api/show/track.getSimilar) and Last.fm API ToS (5 req/s, cache ≥1 week, non-commercial)
- [LB Radio prompt reference (ListenBrainz/Troi)](https://troi.readthedocs.io/en/latest/lb_radio.html)
- Local evidence: [spikes/webview2-widevine-probe/README.md](spikes/webview2-widevine-probe/README.md)
