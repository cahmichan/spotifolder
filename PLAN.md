# Spotifolder: Minimal Spotify Client for Windows. Build Plan

Status: **authoritative plan**, v2, 2026-10-07. It supersedes the original proposal.
Execution started 2026-10-07: Phase 0 prototypes and evidence are under `spikes/`. The user's Spotify dashboard rejected the portless callback during registration and accepted `http://127.0.0.1:8888/callback`; the app uses that fixed port. Treat this as an explicit exception to the ephemeral-port design below.

**Phase 1 authorized 2026-10-07:** The user explicitly instructed “Continue with phase 1” after the Phase 0 findings were reported. Proceed with the core player while keeping unresolved playback, performance and radio gates recorded. This changes execution order; it does not turn those gates into passes. Phase 1 evidence is in `PHASE1_RESULTS.md`. Search and radio actions remain Phase 2/3 work; their shell destinations are present in Phase 1.
Evidence and reasoning for every decision are in [ARCHITECTURE_REVIEW.md](ARCHITECTURE_REVIEW.md).
Deployment: **personal use only, one user, never distributed.**

---

## 1. Product

A keyboard-driven Windows music player for one Spotify Premium account. It does five things well:

1. **Play** with standalone playback; the official Spotify app is not needed.
2. **Search** with Ctrl+K.
3. **Library** of playlists, liked songs and saved albums, visible instantly from cache.
4. **Queue** that is app-owned and fully editable.
5. **Radio** built from a seed track or artist, with a Familiar ↔ Adventurous slider.

### Non-goals (permanent)

- Podcasts, audiobooks, social features, a home feed, concerts, merch, Canvas or lyrics
- Cross-platform support
- Cloud backend, ML, LLMs, vector DBs
- Multiple accounts; distribution, installers or auto-update
- Scrobbling Spotify plays to third parties

### Hard platform constraints (Spotify Development Mode, 2026)

Design around these. They will not change in your favor.

| Constraint | Design consequence |
|---|---|
| Premium required (owner and listener) | Detect a non-Premium account through the SDK `account_error` event |
| Batch metadata endpoints removed | Cache everything; fetch single items lazily |
| `popularity`, `followers`, artist top-tracks removed | Popularity and top tracks come from Last.fm |
| Search max 10 per type | Results palette shows ≤10 per group |
| Playlist items readable only for owned/collaborative playlists | Followed playlists are play/shuffle-only |
| Refresh token absolute lifetime 6 months | Re-login flow with an advance warning |
| Spotify queue API is append-only | App owns the queue (§5.3) |
| Rate limits undisclosed; shared per-account budget | Single prioritized request scheduler (§5.2) |
| Redirect URI must be `http://127.0.0.1:<port>` (no `localhost`) | Loopback listener on an ephemeral port |

---

## 2. Stack

| Layer | Choice | Notes |
|---|---|---|
| Shell | **Tauri 2** | Uses system WebView2, which provides the Widevine CDM |
| Core | **Rust** (stable) | Auth, HTTP, scheduler, SQLite, sync, queue, radio |
| UI | **SolidJS + TypeScript + Vite** | No router library, no CSS framework, no state library |
| Web runtime | **WebView2 Evergreen** | Do not use the Fixed Version runtime |
| Playback | **Spotify Web Playback SDK** | Loaded from `https://sdk.scdn.co/spotify-player.js` |
| Catalogue and control | **Spotify Web API** | ~20 hand-written endpoints; no wrapper crate |
| Similarity | **Last.fm API** | The only provider in v1 |
| Storage | **SQLite** via `rusqlite` (`bundled`) | WAL; one writer thread |
| Secrets | **Windows Credential Manager** via `keyring` | Refresh token only |

### Dependencies

**Rust**

- `tauri`
- `tauri-plugin-opener`
- `tauri-plugin-single-instance`
- `tauri-plugin-window-state`
- `tokio` (rt-multi-thread, macros, time, sync)
- `reqwest` (rustls-tls, json, gzip)
- `serde`, `serde_json`
- `rusqlite` (bundled)
- `keyring` (Windows native backend)
- `rand`, `sha2`, `base64`, `url`
- `thiserror`
- `tracing`, `tracing-subscriber` (file appender)
- `unicode-normalization`

**npm**

- `solid-js`
- `@tauri-apps/api`
- `@tanstack/solid-virtual`
- Dev: `vite`, `vite-plugin-solid`, `typescript`, `@tauri-apps/cli`

**Explicitly excluded**

| Package | Reason |
|---|---|
| `rspotify` | Lags the 2026 API changes |
| `tauri-plugin-sql` | Exposes raw SQL to the webview |
| `tauri-plugin-stronghold` | Unnecessary; Credential Manager covers it |
| `tauri-plugin-fs`, `tauri-plugin-shell`, `tauri-plugin-http` | Must not be exposed to the webview |
| Any ORM, router or state library | Unneeded for an app this size |

Add a dependency only when it removes more code than it adds.

---

## 3. Repository layout

```
spotifolder/
├─ PLAN.md  ARCHITECTURE_REVIEW.md
├─ spikes/
│  ├─ webview2-widevine-probe/        (done)
│  ├─ phase0-playback/                (Tauri + vanilla TS)
│  └─ phase0-results.md
├─ src/                               SolidJS frontend
│  ├─ main.tsx  App.tsx  ipc.ts       ipc.ts = typed wrappers for every command/event
│  ├─ player/sdk.ts                   SDK loader, connect/reconnect, state forwarding
│  ├─ keys.ts                         global keyboard dispatcher
│  ├─ state.ts                        app-wide signals (view, nowPlaying, queue, library)
│  ├─ views/  Search.tsx  Library.tsx  Collection.tsx  Radio.tsx  Queue.tsx
│  ├─ components/  NowPlayingBar.tsx  TrackList.tsx (virtualized)  Palette.tsx  Artwork.tsx
│  └─ styles.css
└─ src-tauri/
   ├─ tauri.conf.json  capabilities/main.json
   └─ src/
      ├─ main.rs  lib.rs              setup, state, command registration
      ├─ commands.rs                  ALL #[tauri::command]s (thin; delegate)
      ├─ error.rs                     AppError → serializable {kind, message}
      ├─ auth.rs                      PKCE, loopback server, refresh, keyring
      ├─ spotify/  mod.rs  client.rs  scheduler.rs  types.rs
      ├─ lastfm.rs                    client + SimilarityProvider trait (one impl)
      ├─ db/  mod.rs  migrations.rs  queries.rs
      ├─ sync.rs                      library/playlist sync
      ├─ queue.rs                     app-owned queue + play_event logging
      ├─ radio/  mod.rs  candidates.rs  resolve.rs  score.rs  normalize.rs
      ├─ bin/radio_cli.rs             Phase 0b spike, kept as a test harness
      └─ perf.rs                      startup marks → perf.log
```

---

## 4. Runtime architecture

```
WebView2 (SolidJS)                              Rust core
──────────────────                              ─────────
views, keys.ts, NowPlayingBar      invoke ──▶   commands.rs ─▶ queue / sync / radio / auth
Spotify Web Playback SDK           ◀── emit ─   events: queue_changed, library_updated,
  getOAuthToken → invoke(access_token)                  radio_status, auth_state, rate_limited
  player_state_changed → invoke(report_player_state)   (debounced, minimal fields)
                                                scheduler ─▶ api.spotify.com / ws.audioscrobbler.com
                                                db (SQLite, WAL) in %APPDATA%\spotifolder\
```

Responsibilities:

- **The webview never calls a network API.** The SDK makes its own connections; everything else goes through Rust.
- **The access token** lives in Rust memory. JS receives it only through `access_token` for the SDK.
- **The refresh token** lives only in Credential Manager.

### 4.1 IPC contract (complete for v1)

**Commands**

| Command | Purpose |
|---|---|
| `auth_status` | `{signedIn, daysUntilReauth}` |
| `login` | Runs the PKCE flow |
| `logout` | Signs out |
| `access_token` | Fresh token for the SDK (refreshes if <5 min left) |
| `library_snapshot` | Playlists, liked count, saved albums (from DB) |
| `collection(kind, id)` | Tracks of playlist/album/liked (DB first; triggers a sync if stale) |
| `search(query)` | Grouped results ≤10 each, cached 10 min |
| `artist(id)` | Artist + albums |
| `play(source, startIndex)` | `source` = `{kind: playlist\|album\|liked\|tracks\|context, id?, uris?}` |
| `queue_get` / `queue_insert_next` / `queue_append` / `queue_remove` / `queue_move` / `queue_clear_upcoming` | Queue editing |
| `set_shuffle(bool)`, `set_repeat(off\|all\|one)` | Playback modes |
| `like(trackId, bool)` | Like/unlike |
| `radio_start(seed: {kind: track\|artist, id}, adventurousness)`, `radio_set_adventurousness`, `radio_stop` | Radio control |
| `report_player_state(state)` | From the SDK, debounced at 250 ms plus immediately on track change/pause |
| `report_device(deviceId \| null)` | SDK ready / not_ready |
| `settings_get` / `settings_set(key, value)` | Settings |
| `perf_mark(name, ms)` | Startup instrumentation |

**Events (Rust → UI)**

| Event | Payload |
|---|---|
| `queue_changed` | Full queue state (small) |
| `library_updated` | `{kinds}` |
| `radio_status` | `{state: idle\|building\|ready\|error, message?}` |
| `auth_state` | Auth status |
| `rate_limited` | `{untilMs}` |
| `remote_playback` | `{deviceName, track}`: another device took over |

**Error shape:** every command returns `Result<T, AppError>`, serialized as `{kind: auth|network|rate_limited|not_found|premium_required|spotify|internal, message}`.

---

## 5. Core subsystems

### 5.1 Authentication

1. Generate a `code_verifier` (64 random bytes, base64url) and a `code_challenge` = S256. Generate `state` (32 random bytes).
2. Bind a `TcpListener` to `127.0.0.1:0` and read back the port.
3. Set the redirect to `http://127.0.0.1:{port}/callback`. Register `http://127.0.0.1/callback` in the Spotify dashboard; a dynamic port is allowed for loopback.
4. Open the system browser with `https://accounts.spotify.com/authorize?...` via `tauri-plugin-opener`.
5. Accept connections until a request with a matching `state` arrives (or 5 min timeout). Reply with a tiny "You can close this tab" page, then close the listener.
6. POST `/api/token` with the code and verifier.
7. Store the refresh token in `keyring` (service `spotifolder`, user `refresh_token`). Store `auth_granted_at` in the `setting` table. Keep the access token and its expiry in memory.
8. On refresh, call `/api/token` with `grant_type=refresh_token`. If the response contains a new refresh token, overwrite the stored one.
9. On `invalid_grant`, set state to `reauth_required`, keep all cached data, and have the UI show a re-login banner.
10. Show a banner from day 170 after `auth_granted_at`: "Spotify login expires in N days".

**Scopes:** `streaming user-read-email user-read-private user-read-playback-state user-modify-playback-state user-library-read user-library-modify playlist-read-private playlist-read-collaborative`.

### 5.2 Spotify client and scheduler

- **Single `Scheduler`.** A tokio task owns all outgoing Spotify requests.
- **Priorities:**
  - P0 user-interactive (search, play, queue edits)
  - P1 playback support (metadata for upcoming tracks)
  - P2 radio resolution
  - P3 background sync
- **Concurrency:** 3 in flight. P3 is paused while any P0 is pending.
- **On 429:** read `Retry-After`, pause all lanes until then, and emit `rate_limited`.
- **On `QUOTA_EXCEEDED`:** pause P2/P3 for 1 h; P0 keeps trying.
- **On 401:** refresh the token once, retry once, then report an auth error.
- **On 5xx and network errors:** retry with exponential backoff (0.5 s, 1 s, 2 s), at most 3 attempts. P0 fails fast after 1 retry.
- **Debug counters:** requests per lane per minute, 429 count, cache hits. Visible in a hidden debug overlay (Ctrl+Shift+D).
- **Types:** every response field except `id`/`uri` is `Option<T>` with `#[serde(default)]`. Never fail deserialization because Spotify removed a field.

Endpoints used:

| Group | Endpoints |
|---|---|
| Profile | `GET /me` |
| Search | `GET /search` (type=track,artist,album,playlist; limit=10) |
| Library | `GET /me/playlists`, `GET /playlists/{id}`, `GET /playlists/{id}/items`, `GET /me/tracks`, `GET /me/albums`, `GET /me/library/contains`, `PUT /me/library`, `DELETE /me/library` |
| Catalogue | `GET /albums/{id}`, `GET /albums/{id}/tracks`, `GET /artists/{id}`, `GET /artists/{id}/albums`, `GET /tracks/{id}` |
| Player | `GET /me/player`, `PUT /me/player` (transfer), `PUT /me/player/play`, `PUT /me/player/shuffle`, `PUT /me/player/repeat` |

Verify the exact parameter names of the library endpoints against the migration guide when implementing.

### 5.3 Playback and the app-owned queue

**Queue model (Rust):**

```rust
enum QueueMode {
    Local,                    // app knows the full list
    External { context_uri }, // followed playlist: play-only
    Remote,                   // another device is playing
}

struct Queue {
    history: Vec<TrackRef>,
    current: Option<TrackRef>,
    upcoming: Vec<TrackRef>,
    mode: QueueMode,
    radio: Option<RadioSession>,
    window: Vec<String>,      // URIs last sent to Spotify
    window_offset: usize,
}
```

**Local mode: the window technique**

- Spotify is given `PUT /me/player/play?device_id=D` with `{"uris": window, "offset": {"position": i}, "position_ms": p}`.
- `window` = current + up to **K = 20** upcoming.
- Spotify then handles next, previous and gapless transitions natively within the window.
- **Re-issue the window** when either:
  - (a) the upcoming list was edited and the edit affects a track within the window, or
  - (b) ≤3 tracks remain in the window and the local `upcoming` has more.
- **Re-issue lazily** at the next track boundary (first state event of a new track with `position < 1500 ms`), passing `position_ms`. This makes the re-buffer glitch land at the track start.
- **Exception:** "Play now" and "Play next" while the next track is <10 s away re-issue immediately.
- **Shuffle is app-side.** Shuffle `upcoming` (Fisher–Yates; un-shuffle restores the original order). Spotify's shuffle state stays **off** in Local mode.
- **Repeat:**
  - `one` → Spotify `repeat=track`
  - `all` → when `upcoming` empties, the app re-appends the source list
  - `off` → stop at the end
- **Next/previous:** use SDK `nextTrack()`/`previousTrack()` inside the window. At the window edges, the app re-issues.

**External mode** (followed playlists, editorial playlists, anything with unreadable items):

- Play by `context_uri` (with Spotify shuffle if requested).
- The Queue view shows "Playing from <name>". Upcoming is read-only and fetched once from `GET /me/player/queue` when the Queue view is opened.

**Remote mode:**

- Triggered when `player_state_changed` reports `null`, or the SDK device becomes inactive and `GET /me/player` (on window focus only) shows another device.
- The UI shows "Playing on X: [Transfer here]".

**Takeover detection:** if a state event's current track URI (or `linked_from` URI) is not in `window`, switch to `Remote` or `External` and drop radio.

**SDK lifecycle (`player/sdk.ts`):**

1. Load the SDK script lazily, after first paint.
2. Create `new Spotify.Player({name: 'Spotifolder', getOAuthToken: cb => invoke('access_token').then(cb), volume})`.
3. Handle `ready` and `not_ready` → `report_device`. Handle `initialization_error`, `authentication_error`, `account_error` (Premium) and `playback_error` → UI toast and logging.
4. **Reconnect watchdog.** Triggers: `not_ready`, a 404 "device not found" from any player call, `online` after `offline`, and `visibilitychange` after >5 min hidden. Action: `player.disconnect()`, `player.connect()`, wait for `ready` (10 s timeout), then re-transfer and resume if the app believed it was playing.
5. **Autoplay.** Call `player.activateElement()` on the first user keypress or click. If Phase 0 shows a gesture is required even then, add `--autoplay-policy=no-user-gesture-required` to WebView2 `additionalBrowserArgs`. Copy Tauri's default args, because setting this replaces them.
6. **Startup does not transfer playback automatically.** The first play command transfers it, so the app doesn't hijack playback on your phone.

**Listening events:** Rust derives `play_event` rows from reported states.

- **Track change:** close the previous event.
  - `played_ms` = last known position (or `duration` if transition was natural).
  - `end_reason` is:
    - `completed` if position ≥ duration − 5 s or ≥ 95%;
    - `skipped` if the change followed a user next/skip command or a position < 95%;
    - `stopped` if the app quit or playback was paused > 30 min.
- **App quit:** close the open event as `stopped`.
- **Source:** set from the queue's current source (`radio`, `playlist`, `album`, `liked`, `search`, `external`).

### 5.4 Library sync (cache-first)

The launch order is binding:

1. Rust opens the DB (migrations run in < 10 ms), creates the window, and starts the scheduler (idle).
2. UI paints the shell, calls `library_snapshot` and renders it from the DB. No spinner if there are rows.
3. Restore auth from keyring and refresh the access token in the background.
4. Lazy-load the SDK (connects in the background).
5. Run P3 sync (below). Emit `library_updated` only if something changed. The UI updates in place, with no list reset and no scroll jump.

**Sync rules** (no blanket TTLs):

| Resource | Rule |
|---|---|
| Playlists list | On launch and on window focus (≥10 min apart): `GET /me/playlists` (all pages). Upsert; delete missing; compare `snapshot_id`. Set `items_readable` = owner is me OR collaborative. |
| Playlist items | Only when the playlist is opened or played, `items_readable = 1`, and `snapshot_id ≠ items_snapshot_id`. Fetch all pages, replace rows in one transaction, set `items_snapshot_id`. |
| Liked songs | On launch and on focus (≥10 min apart). Page `GET /me/tracks` newest-first (limit 50) until a page contains a known `(id, added_at)`; insert new rows. Then if server `total` ≠ local count, schedule a full resync (≤1/day) to catch removals. |
| Saved albums | Same as liked songs, with `GET /me/albums`. |
| Metadata | Stored whenever seen in any response. Single GETs only when a view needs a missing item. |
| Artwork | URLs only. The browser HTTP cache handles the bytes. Use the 64 px variant in lists and 300 px in Now Playing, with `loading="lazy"` and `decoding="async"`. |

### 5.5 Search

- Ctrl+K opens the palette overlay. Debounce 120 ms; minimum 2 characters; cancel stale requests (generation counter).
- Make one call: `GET /search?type=track,artist,album,playlist&limit=10`. Cache by normalized query for 10 min in memory.
- **Local-first:** before the network result arrives, show instant matches from the DB (playlist names, liked track titles) under a "Your library" group.
- Groups appear in order: Tracks, Artists, Albums, Playlists. ↑/↓ moves across groups and Tab jumps to the next group.

| Key | On a track | On anything else |
|---|---|---|
| Enter | Play it, with the queue = the search result tracks after it | Open it |
| Shift+Enter | Add to queue | — |
| Ctrl+Enter | Start radio from it | — |
| Esc | Close the palette | Close the palette |

### 5.6 Radio

**Provider trait** (one implementation):

```rust
trait SimilarityProvider {
    async fn similar_tracks(&self, artist: &str, title: &str) -> Result<Vec<SimTrack>>;   // name, artist, match, listeners, mbid?
    async fn similar_artists(&self, artist: &str) -> Result<Vec<SimArtist>>;              // name, match
    async fn top_tracks(&self, artist: &str) -> Result<Vec<TopTrack>>;                    // name, listeners/playcount, rank
}
```

- **Last.fm methods:** `track.getSimilar` (limit 100, autocorrect=1), `artist.getSimilar` (limit 50), `artist.getTopTracks` (limit 20).
- **Throttle:** 4 req/s.
- **Cache:** responses are cached in `similarity_cache` for 30 days (Last.fm ToS minimum: 7).

**Candidate generation** (adventurousness `a` ∈ [0,1]):

1. Seed track (title, primary artist), or a seed artist.
2. **Track pool:** `similar_tracks(seed)`. Keep `match ≥ 0.3 − 0.25a`. Skipped for Artist Radio.
3. **Artist pool:**
   - Take `similar_artists(seed artist)`, keep the top `10 + 30a` by match, and sample `6 + 6a` of them (weighted by match).
   - For each sampled artist, take `top_tracks`, with candidate sim = `artist_match × 0.9^rank`.
4. **If `a > 0.6`:** add second-degree artists. Take 2 sampled similar artists' `similar_artists`, with match = m1 × m2, excluding first-degree ones.
5. **Seed artist inclusion:** Artist Radio includes the seed artist's top tracks at sim 0.8 (setting `allow_seed_artist`, default on). Track Radio includes them at most once per 10 tracks.
6. **Cold or sparse fallback:** if the track pool has <10 items, rely on the artist pool. If Last.fm doesn't know the artist, set `radio_status = error("Not enough data for this seed")` and offer to play the artist's albums instead.
7. **Familiar boost** (free): add liked tracks (from `library_item`) whose artist is in the artist pool, with sim = artist_match.

**Resolution** (Last.fm names → Spotify IDs), for the **top 30 scored candidates only**:

- **Normalize:**
  - Apply NFKD, lowercase and strip diacritics.
  - Remove `(feat. …)` and `[...]`, and remove suffixes ` - <year> remaster(ed)`, ` - remaster(ed)`, ` - radio edit`, ` - single version`, ` - mono/stereo`.
  - Turn `&` into `and`; strip punctuation; collapse whitespace.
- **Artist:** look up the `resolution` key `a|norm`; on a miss, `search type=artist q=artist:"X" limit=5`. Accept an exact normalized match, taking the first one in Spotify's order. If >1 exact match, confidence = 0.7, else 1.0.
- **Track:** look up the key `t|norm_artist|norm_title`; on a miss, `search type=track q=track:"T" artist:"A" limit=5`. Accept only if:
  - the result's artists include the resolved artist ID, **and**
  - the normalized titles are equal (or the result title is the normalized title + only stripped suffixes), **and**
  - the title doesn't match `\b(live|karaoke|tribute|instrumental|cover|acoustic version)\b` unless the source title does.

  Among accepted results, prefer non-compilation album types.
- Store the result, including `spotify_id = NULL` for unresolvable keys, with a 30-day retry.
- **Deduplicate** by ISRC if present (`external_ids`), else `(primary_artist_id, norm_title)`.

**Scoring** (v1, complete):

```text
pop     = log10(listeners+1) / log10(max_listeners_in_pool+1)
known   = 1 if artist has a liked track or ≥2 completed plays, else 0
unheard = 1 if track has no play_event, else 0

score = 0.55*sim
      + 0.20*((1-a)*pop   + a*(1-pop))
      + 0.25*((1-a)*known + a*unheard)

drop if: played in last 72 h, already in this session, unresolved
score *= 0.5 if resolution confidence < 0.8
```

**v2 penalties** are added in Phase 4 only if the skip-rate data justifies them:

- `score *= 0.4^early_skips(track, 90d)`
- `score *= 0.8^early_skips(artist, 30d)`
- `score *= 1.15` if a track was completed ≥3 times (replay bonus, Familiar side only)

**Sequencing:**

- Sample by weight: `P ∝ exp(score / T)` with `T = 0.15 + 0.35a`.
- Rejection rules:
  - same artist in the last 4 picks;
  - artist already twice in the last 20;
  - same album as the previous pick.
- If rules block everything, relax them in reverse order.

**Rolling refill:**

- Start with 15 tracks. When `upcoming` from radio drops below 5, build the next 15 in the background.
- **Seed pool for each refill:**
  - 50% from the original seed, always (an anchor against drift);
  - 50% from the last 3 *completed* (not skipped) radio tracks.
- An early skip removes that track's contribution from the next refill.
- The slider change applies from the next refill; it does not rebuild the current queue.

**Radio quality metric:** the early-skip rate (skipped < 30 s) per radio session, shown in the debug overlay. Target **< 25%**.

### 5.7 Keyboard map

The global dispatcher lives in `keys.ts`. Bindings marked † are ignored while a text input is focused.

| Key | Action |
|---|---|
| Space † | Play/pause |
| Ctrl+→ / Ctrl+← † | Next / previous |
| Shift+→ / Shift+← † | Seek ±10 s |
| Ctrl+↑ / Ctrl+↓ | Volume ±5% |
| Ctrl+K | Search palette |
| Ctrl+L | Library |
| Ctrl+Q | Queue |
| Ctrl+R | Radio (overrides reload, which is disabled) |
| Ctrl+N | Now Playing |
| Ctrl+D | Like/unlike the current track |
| ↑/↓, PgUp/PgDn, Home/End | Move selection in lists |
| Enter / Shift+Enter / Ctrl+Enter | Play / queue / radio from the selection |
| Delete (in Queue) | Remove the track |
| Alt+↑/↓ (in Queue) | Move the track |
| Esc | Close overlay / back |
| / | Filter the current list (client-side) |
| Ctrl+Shift+D | Debug overlay |

In release builds, disable WebView2 browser accelerators, devtools and the context menu. In Phase 1, verify that Ctrl+P, Ctrl+F, F5, F12, Ctrl+Shift+I and Alt+← are inert.

### 5.8 UI

- **Layout:** a single window with a slim left rail (Search, Library, Radio, Queue, Now Playing), a main pane and a bottom Now Playing bar. There is no home screen; launch opens Library.
- **Lists:**
  - One virtualized `TrackList` component (row height fixed at 44 px).
  - Columns: #, title/artist, album, duration.
  - Keyboard selection is separate from the playing indicator.
- **Collections:** an owned playlist, album or liked songs shows a header (Play, Shuffle, Radio) plus the TrackList. A followed playlist shows the header with a note: "Track list unavailable (Spotify API restriction)".
- **Radio view:**
  - The seed (pick the current track or search).
  - The slider: Familiar ↔ Adventurous, 5 detents.
  - Toggles: Avoid recently played (on) and Allow seed artist (on).
  - The upcoming list.
- **Theming:** one dark theme with CSS variables. System font. No animations except the progress bar.
- **Attribution (Spotify policy):** show Spotify-sourced content with a link back. Use "Open in Spotify" on context menus and headers, which opens `https://open.spotify.com/...`.

---

## 6. Data model

This is the full v1 schema. Migrations are tracked by `PRAGMA user_version`. On open, set `journal_mode=WAL`, `synchronous=NORMAL` and `foreign_keys=ON`. All writes go through one writer task; reads go through a small pool (2 connections). Timestamps are Unix ms.

```sql
CREATE TABLE track (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, norm_title TEXT NOT NULL,
  artists_display TEXT NOT NULL, primary_artist_id TEXT NOT NULL,
  album_id TEXT, album_name TEXT, image_url TEXT,
  duration_ms INTEGER, isrc TEXT, fetched_at INTEGER NOT NULL
);
CREATE INDEX track_isrc ON track(isrc);
CREATE INDEX track_artist_title ON track(primary_artist_id, norm_title);

CREATE TABLE artist (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, norm_name TEXT NOT NULL,
  image_url TEXT, fetched_at INTEGER NOT NULL
);

CREATE TABLE album (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, artists_display TEXT NOT NULL,
  image_url TEXT, release_year INTEGER, fetched_at INTEGER NOT NULL
);

CREATE TABLE playlist (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, owner_name TEXT, image_url TEXT,
  snapshot_id TEXT NOT NULL, item_count INTEGER,
  items_readable INTEGER NOT NULL, items_snapshot_id TEXT,
  sort_order INTEGER NOT NULL
);

CREATE TABLE playlist_item (
  playlist_id TEXT NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
  position INTEGER NOT NULL, track_id TEXT NOT NULL, added_at INTEGER,
  PRIMARY KEY (playlist_id, position)
);

CREATE TABLE library_item (
  kind TEXT NOT NULL CHECK (kind IN ('track','album')),
  id TEXT NOT NULL, added_at INTEGER NOT NULL,
  PRIMARY KEY (kind, id)
);
CREATE INDEX library_recent ON library_item(kind, added_at DESC);

CREATE TABLE radio_session (
  id INTEGER PRIMARY KEY, seed_kind TEXT NOT NULL, seed_id TEXT NOT NULL,
  adventurousness REAL NOT NULL, started_at INTEGER NOT NULL
);

CREATE TABLE play_event (
  id INTEGER PRIMARY KEY, track_id TEXT NOT NULL, artist_id TEXT NOT NULL,
  started_at INTEGER NOT NULL, played_ms INTEGER NOT NULL, duration_ms INTEGER NOT NULL,
  end_reason TEXT NOT NULL CHECK (end_reason IN ('completed','skipped','stopped')),
  source TEXT NOT NULL, radio_session_id INTEGER REFERENCES radio_session(id)
);
CREATE INDEX play_track ON play_event(track_id, started_at);
CREATE INDEX play_artist ON play_event(artist_id, started_at);

CREATE TABLE similarity_cache (
  provider TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL,
  payload TEXT NOT NULL, fetched_at INTEGER NOT NULL,
  PRIMARY KEY (provider, kind, key)
);

CREATE TABLE resolution (
  key TEXT PRIMARY KEY, spotify_id TEXT, confidence REAL NOT NULL, resolved_at INTEGER NOT NULL
);

CREATE TABLE sync_state (
  resource TEXT PRIMARY KEY, cursor TEXT, total INTEGER, synced_at INTEGER NOT NULL
);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

Signals derived by query rather than stored:

| Signal | Query |
|---|---|
| Liked | `library_item` |
| Added to own playlist | `playlist_item` ⋈ `playlist.items_readable` |
| Replays | `COUNT(play_event WHERE end_reason='completed')` |
| Early skip | `end_reason='skipped' AND played_ms < 30000` |

**Housekeeping on startup** (background, ≤ once/day):

- Delete `similarity_cache` rows older than 90 days.
- Delete unresolved `resolution` rows older than 30 days.
- Run `PRAGMA optimize`.

**Settings keys:**

- `auth_granted_at`, `volume`, `last_view`, `radio_adventurousness`
- `radio_avoid_recent`, `radio_allow_seed_artist`
- `lastfm_api_key` (if not compiled in)

---

## 7. Security

| Area | Rule |
|---|---|
| Secrets | Refresh token → Credential Manager only. Access token → Rust memory; JS gets it only via `access_token`. No client secret exists (PKCE). |
| OAuth | System browser only. S256 PKCE, `state` verified, listener on `127.0.0.1` with an ephemeral port, single use, 5-min timeout. |
| Capabilities | `capabilities/main.json` grants **only** the app's own commands plus `core:event:default`, `core:window:default` and the window-state plugin. No fs/shell/http/sql plugins. `withGlobalTauri: false`. |
| CSP | `default-src 'self'; script-src 'self' https://sdk.scdn.co; frame-src https://sdk.scdn.co; img-src 'self' data: https://i.scdn.co https://*.scdn.co https://*.spotifycdn.com; style-src 'self' 'unsafe-inline'; connect-src 'self' ipc: http://ipc.localhost`. Adjust only on observed violations. |
| Navigation | `on_navigation` allows only the app origin. New windows are blocked. External links open via the opener, allowlisted to `https://open.spotify.com/` (and `https://www.last.fm/` for attribution). |
| XSS | Text bindings only; `innerHTML` is banned (lint rule). Playlist descriptions are entity-decoded to plain text. |
| Logs | `%APPDATA%\spotifolder\logs\`, rotated at 5 MB × 3. Never log tokens, auth codes, callback query strings or `Authorization` headers. |
| Release build | Devtools off, context menu off, browser accelerators off. |
| Last.fm key | Compiled in via `env!` from a git-ignored `.env`. If the source is ever pushed to a public repo, rotate the key. |

---

## 8. Performance budgets

These are measured continuously from Phase 1 onward. `perf.rs` writes one line per launch to `perf.log`. Reference machine: this PC.

| Metric | Budget | Measured by |
|---|---|---|
| Launch → shell first paint | ≤ 300 ms warm, ≤ 800 ms cold | Rust `Instant` at `main` + `perf_mark('first_paint')` at first rAF |
| Launch → cached library rows visible | ≤ 500 ms warm, ≤ 1.2 s cold | `perf_mark('library_rendered')` |
| Launch → SDK ready (non-blocking) | ≤ 3 s | `perf_mark('sdk_ready')` |
| Play command → playing | p50 ≤ 800 ms, p95 ≤ 2 s | Command timestamp → first state event with `!paused && position > 0` |
| Search → network results | p50 ≤ 350 ms | Frontend timing |
| Local library filter | ≤ 16 ms per keystroke at 10k tracks | Frontend timing |
| `collection()` from DB | ≤ 20 ms at 10k tracks | `tracing` span |
| Memory, playing (all WebView2 processes + app) | ≤ 250 MB working set | `scripts/mem.ps1` (sums processes using the app's WebView2 user-data folder) |
| Memory, idle 30 min | ≤ 200 MB | Same |
| CPU, paused & minimized | < 0.2% average over 5 min | `Get-Counter` / Process Explorer |
| CPU, playing | < 2% of one core | Same |
| API calls, paused | 0 / min | Scheduler counters |
| API calls, playing (no user input) | ≤ 2 / min | Scheduler counters |
| Radio refill, cold cache | ≤ 60 Spotify calls, ≤ 8 s | Radio log |
| Radio refill, warm (after 2 weeks) | similarity cache hit ≥ 70%, resolution hit ≥ 50% | Radio log |

**Rule:** a regression of more than 20% on any startup metric blocks the phase exit until it is explained.

---

## 9. Phases

Each phase has an explicit exit gate. Do not start a phase until the previous gate passes.

### Phase 0a: Playback feasibility spike (1–2 evenings)

**Build:** `spikes/phase0-playback/`. Tauri 2, vanilla TS, Rust for PKCE and keyring only. A minimal button UI with the production CSP.

Prerequisites:

- A Spotify developer app in Development Mode, owned by your Premium account, with redirect `http://127.0.0.1/callback`.
- A Last.fm API account, for 0b.

| # | Test | Pass |
|---|---|---|
| 1 | PKCE login via the system browser | Tokens obtained; refresh token visible in Credential Manager |
| 2 | Restart app → refresh | New access token without the browser |
| 3 | Load SDK | `ready` + `device_id` ≤ 5 s; zero CSP violations |
| 4 | Transfer + play one track URI | Audible ≤ 2 s |
| 5 | Play a 3-URI list untouched | All three play in full; no auto-skip; no `playback_error` |
| 6 | pause / resume / seek / next / prev / volume via SDK | Each takes effect in < 500 ms and emits a state event |
| 7 | **Window re-issue:** mid-track `play` with the same URI, `offset`, `position_ms` | Gap measured and recorded (target < 300 ms); position preserved ±1 s |
| 8 | Phone sees the device; transfer phone → app | Works |
| 9 | Quit Spotify Desktop (no `Spotify.exe`), reboot, repeat 3–6 | Pass |
| 10 | Minimized 15 min, then hidden 15 min, ≥2 track boundaries | Audio continuous; state correct on restore |
| 11 | Cold launch, first Play from a keypress | Plays (record whether `activateElement` or the autoplay flag was needed) |
| 12 | Play continuously > 60 min | Token renewed via `getOAuthToken`; no interruption |
| 13 | Sleep 5 min / Wi-Fi off for 30 s | Recovers ≤ 10 s after reconnect (watchdog allowed) |
| 14 | Media keys and the volume flyout | Record whether the overlay and keys work with no custom code |
| 15 | **Release build** (`tauri build`) repeats 3–7 | Pass |
| 16 | Measure | First paint, `sdk_ready`, play latency, memory while playing |

**Gate:**

- **PASS:** 1–9, 12 and 15 pass, and 10 and 13 pass or are recoverable. → Phase 1.
- **CONDITIONAL:** 10 fails → drop "hide to tray while playing"; minimize only.
- **FAIL:** 4, 5 or 15 fail → stop. Prototype the fallback in this order:
  1. **Electron + castLabs ECS + VMP signing.** Same UI and SDK; core logic ported to a Node sidecar or kept as a Rust sidecar binary over stdio.
  2. **Connect remote control** of the official Spotify app (launched minimized). The rest of this plan is unchanged except §5.3, which becomes remote control.

  Re-plan only after the fallback passes the same table.

### Phase 0b: Radio quality spike (parallel with 0a, 1–2 evenings)

**Build:** `src-tauri/src/bin/radio_cli.rs`. It uses the real `lastfm.rs`, `radio/` and the scheduler. Auth comes from the keyring token written by 0a.

**Run:** 10 seeds you know (mixed genres, 2 obscure). Print 25-track stations at a = 0.2 and a = 0.8.

**Gate:**

- ≥ 85% of top-30 candidates resolve with confidence 1.0.
- 0 duplicate songs per station.
- ≤ 60 Spotify calls per cold station.
- You'd keep ≥ 15/25 tracks on ≥ 8/10 seeds.

On failure, iterate the normalization and resolution rules first, the weights second. Evaluate ListenBrainz LB Radio as a candidate source only if Last.fm data itself is the problem.

### Phase 1: Core player (≈1 week)

- Scaffold the final app (§3). Port auth from 0a.
- Build `spotify/` (client, scheduler, types), `db/` (migrations v1 = full §6 schema), `perf.rs` and `error.rs`.
- Build `queue.rs` with Local mode, the window technique, app-side shuffle and repeat, and `play_event` logging.
- Build the SDK wrapper with the reconnect watchdog.
- UI:
  - shell + rail;
  - NowPlayingBar (artwork, title, artist, progress/seek, controls, volume, like);
  - Queue view (edit operations);
  - `keys.ts` full map;
  - release-build accelerator lockdown.
- Window state persistence; single instance.

**Gate:**

- Play a hard-coded album via the queue.
- Edit the queue while playing; the change takes effect at the next boundary.
- Skip/complete events appear correctly in `play_event` (verified by SQL).
- Startup budgets met for the shell.
- No CSP violations.

### Phase 2: Library and search (≈1 week)

- `sync.rs` per §5.4: playlists, items, liked songs, saved albums.
- Library view, Collection view (owned and followed variants), Artist view.
- Search palette per §5.5 (local-first plus network).
- External queue mode for followed playlists; Remote mode and takeover detection.

**Gate:**

- With your real library: cold and warm launch budgets met (§8).
- Second launch renders the library with zero network calls before first paint.
- Sync makes 0 item calls for unchanged playlists.
- All §5.7 keys work.

### Phase 3: Radio v1 (≈1 week)

- Promote the 0b engine. Add rolling refill, the Radio view, the slider and toggles, "Start radio" from track, artist and palette (Ctrl+Enter), and the `radio_status` event.
- Debug overlay: per-session early-skip rate, calls per refill, cache hit rates.

**Gate:**

- 10 real listening sessions logged.
- Early-skip rate measured.
- Refill never lets the queue run dry (≥ 5 upcoming at all times while radio is active, network permitting).

### Phase 4: Radio v2 (optional, data-driven)

- Add the §5.6 v2 penalties behind a setting.
- A/B over ≥ 10 sessions each.
- **Keep only if** the early-skip rate drops by ≥ 5 percentage points. Otherwise remove the code.

Offline continuation authorized 2026-10-07: prepare a read-only cohort evaluator while listening data is unavailable. Compare mean per-session rates across at least ten valid sessions per cohort, with balanced seeds/settings reviewed separately. Zero-ended sessions do not count. Do not add or enable v2 penalties without the prerequisite listening evidence.

### Phase 5: Windows polish (as needed)

- Media keys and overlay: if not free (0a #14), implement System Media Transport Controls in Rust via `windows` crate `ISystemMediaTransportControlsInterop::GetForWindow`, mapping its button events to queue commands and updating metadata on track change. Simpler fallback: `tauri-plugin-global-shortcut` for MediaPlayPause, MediaNextTrack and MediaPrevTrack.
- Tray icon (show/hide, play/pause, quit), only if 0a #10 passed for the hidden state.
- Start with Windows: off by default; a registry Run key via a setting.
- Re-auth banner and countdown (if not done in Phase 1).

### Phase 6: Performance pass

- Profile only metrics that are over budget in `perf.log` or `mem.ps1`.

Offline continuation authorized 2026-10-07: implement opt-in Windows preferences using the documented media-key fallback; defer tray and SMTC overlay acceptance. Profile read-only cache copies and implement measured local search improvements while preserving live startup/audio/memory gates. See PHASE4_6_OFFLINE_RESULTS.md and its before/after evidence. This authorization allows independent implementation progress, not acceptance of failed Phase 0/3 gates.
- Candidates, in likely order of payoff:
  - SDK load timing;
  - artwork sizes;
  - list re-render granularity;
  - SQLite query plans (`EXPLAIN QUERY PLAN`);
  - IPC payload sizes (send IDs plus deltas, not whole lists).

---

## 10. Testing strategy (proportionate)

| What | How |
|---|---|
| Normalization, resolution matching, scorer, sequencer rules, end-reason derivation, queue window math, shuffle/unshuffle | Rust unit tests with fixed fixtures (recorded Last.fm/Spotify JSON in `src-tauri/tests/fixtures/`) |
| Schema and migrations | Test opens an in-memory DB, runs migrations, runs every query once |
| Sync logic | Unit tests against fixture pages (unchanged snapshot → 0 item calls; added liked tracks → stops at the known ID) |
| Scheduler | Tests with a mock HTTP server: 429 + Retry-After pauses all lanes; priority ordering; 401 refresh-once |
| Radio quality | `radio_cli` regression run on the 10 spike seeds after any radio change; compare outputs by eye plus metrics |
| Playback, SDK, WebView2 | Manual checklist = the Phase 0a table, re-run after WebView2 runtime major updates and before each phase exit |
| Performance | `perf.log` + `mem.ps1` at every phase gate |

No frontend unit-test framework in v1. The UI is thin, so test it by using it.

---

## 11. Risks and standing mitigations

| Risk | Mitigation built into this plan |
|---|---|
| Spotify license or SDK fails in WebView2 | Phase 0a gate + defined fallbacks; startup EME self-check with a clear error message |
| WebView2 runtime update regresses | Re-run the Phase 0a checklist on major runtime changes; the version is logged at startup |
| Further Dev Mode cuts or field removals | Hand-written, Option-typed client; all endpoints in one file |
| Client ID revoked (policy) | Single user, no distribution, no scrobbling. If it happens, create a new Client ID under the same account (cap is 25) |
| Rate limiting | One prioritized scheduler, cache-first, snapshot-based sync, resolve only the top 30 candidates |
| 6-month token expiry | Countdown banner; reauth keeps all local data |
| Radio quality | 0b gate before any radio UI; skip-rate metric; v2 only if it measurably helps |
| Scope creep | §1 non-goals are permanent; anything new needs a written reason in this file |

---

## 12. Definition of done (v1)

- [ ] Launch to usable library ≤ 500 ms warm, with no spinner, on the real library
- [ ] Plays with Spotify Desktop not installed or not running, including after reboot, sleep and network loss
- [ ] Every v1 action reachable from the keyboard (§5.7)
- [ ] Search, library (owned + followed + liked + albums), queue editing, Track and Artist radio all working
- [ ] Radio early-skip rate measured and < 25%, or a written decision to accept the measured value
- [ ] Memory ≤ 250 MB while playing; 0 API calls while paused
- [ ] No tokens in SQLite, logs or JS storage; CSP clean; devtools off in release
- [ ] Re-auth path tested by deleting the keyring entry


## Phase 3 implementation reconciliation (2026-10-07)

The user authorized Phase 3 directly through HANDOVER_PHASE3.md. Previous listening/native gates remain open. See PHASE3_RESULTS.md for evidence and limitations.

The resolution ceiling remains 30 candidates per build and ambiguity remains confidence 0.7 when multiple normalized names match. Before resolution, the ranked pool now reserves diversity: at most four candidates per artist, three from a track seed's artist. Session/recent exclusions with cached identities happen before this selection where possible; every resolved result is checked again by ID, ISRC and normalized primary-artist/title. For the verified Spotify seed artist, searches use the seed's ID to select among same-name artists. A unique cached Spotify primary-artist ID corroborating the same normalized artist/title is also used as identity evidence; absent IDs remain unresolved, and the original confidence rule is retained. This adds identity evidence without changing the strict confidence gate.

For rolling refills with completed tracks, up to 15 resolution slots come from the original seed pool and up to 15 new slots from the last three completed radio tracks. Shared candidates may serve either source. Sequencing selects eight anchored tracks and seven from the completed-track pool, carrying recent sequence context across both portions; eight is the integer rounding of the 50% anchor for a 15-track batch. If no completed tracks exist, the original seed supplies the batch. A same-session early skip after a completion excludes that track from evolving seeds. If a full 15 cannot survive exclusions/sequencing, the service reports sparse data and preserves the playable queue. Unknown track errors from Last.fm use artist fallback; network errors are retained.

Stop radio disables generation and cancels the pending task, preserving current/upcoming occurrences. Each generated occurrence carries its session ID, including through shuffle, repeat and restore; manually appended tracks have no radio session ID and cannot contribute radio refill seeds or session metrics. A stopped radio queue can still play, with its original occurrence attribution. Radio does not resume generation or playback at startup. An unrelated context/remote takeover, local replacement, queue clear or logout stops generation.

Transient refill retries are bounded to three failed attempts, with 10/20/40-second backoff; Spotify Retry-After takes precedence. Seed reads and builds have bounded timeouts. Diagnostics count radio-lane HTTP attempts (including retries), separate from library/playback lanes. Early-skip rate is radio-session events with end_reason=skipped and played_ms<30000 divided by that session's completed+skipped events; stopped events are excluded and the zero-denominator value is null. Phase 4 penalties remain outside this implementation.

Resolution payloads use the existing similarity_cache table with kind=resolution-v1; the resolution table retains its ID/confidence/time ledger. Both successful and negative resolution payloads expire after 30 days. The production writer handles every cache/session/history write; no schema migration or prototype-cache import is required.

