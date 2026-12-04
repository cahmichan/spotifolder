# Handover: Polish Radio, discovery and UI (2026-12-04)

Branch: `claude/project-thread-1l7ti4` (pushed, no PR yet). Delete this file once the work is picked up.

## Goal (from Syahmi)

Make Spotifolder something they'd rather use than the official Spotify app. Priorities:

1. **Radio mix quality**: stations should keep the seed's sound/"tonality" (e.g. a Deftones seed should stay in that sonic lane).
2. **Discovery through search**: hop between correlated artists (Deftones → Hum → Failure → Cave In…).
3. **UI/UX feel**: should feel like a real, loved app.

Preferences: test on their Windows PC rather than only in the cloud. Keep live testing moderate because of Spotify rate limits: space station builds about 60 s apart, never in bursts.

## Agreed plan

1. ✅ Radio stays in the same sound (Last.fm tag matching): implemented, not yet tested live.
2. ⏳ Test new Radio on the PC: A/B with and without sound matching. **Blocked, see below.**
3. ○ Explore view for discovery: a dedicated view (assumed; the user didn't choose between a view and the palette) with clickable "sounds like" tags, similar-artist hopping, and one-click Radio from anywhere.
4. ○ UI/UX polish pass: run the app on the PC, screenshot every screen, critique together, then fix (now playing, Radio view, transitions, empty states, keyboard flow).
5. ○ (Optional) Listen and tune: after about a week of normal use, tune weights from the recorded early-skip data.

## Key constraint

Spotify's audio-features (tempo/key/energy/valence) and recommendations endpoints are unavailable to dev-mode apps (removed Nov 2024). "Sound similarity" therefore comes from **Last.fm top tags**.

## What was built (step 1)

- `src-tauri/src/radio/sound.rs` (new):
  - Tag fingerprints from `artist.getTopTags` / `track.getTopTags`. Noise tags are dropped ("seen live", nationalities, decades, the artist's own name).
  - Cosine similarity between fingerprints.
  - `adjust()`: blends the match into the score with weight `0.6 − 0.35a`. A candidate is dropped when its match is `< 0.12·(1−a)`. Unknown tags get a neutral penalty.
- `lastfm.rs`: `artist_tags` / `track_tags` on `SimilarityProvider`, with default no-op impls so the test providers don't change. These calls use the existing 30-day cache.
- `radio/service.rs`:
  - `seed_fingerprint()`: when the seed is a track, track tags are blended with artist tags if the track has 3 or more tags.
  - `sound_filter()`: runs after v1 scoring and before `diverse_top`. It checks tags for up to 20 artists. On refills, that budget is split between the anchor pool and the evolving pool, so completed-track seeds can't drift the station.
  - New `match_sound` field on `BuildInput` / `Status`.
  - New `sound_match_mean` metric.
- `desktop.rs`: `radio_match_sound` setting (default on), plumbed through `radio_set_adventurousness` (`matchSound`).
- `src/radio.tsx`: new "Stay close to the seed's sound" toggle.
- `radio_cli`: prints the `[0.xx]` sound match per track. `--no-sound` disables matching for A/B runs.
- Tests: unit tests in `sound.rs`, and `sound_filter_drops_genre_jumps_and_ranks_matches_first` in `service.rs`.

Verified in the cloud (Linux): Rust lib tests (60 pass), `clippy --all-targets -D warnings`, `tsc --noEmit`, and frontend tests (20 pass).

**Not verified:** `--features desktop` compile (Windows only), and real stations.

## Where step 2 stopped

`C:\Users\admin\Downloads\Spotifolder` on the PC holds only the built exe: no source and no `.env`. The PC has git 2.56, Rust 1.99 and Node 24.

The user chose to clone a fresh copy into `C:\Users\admin\Downloads\Spotifolder\repo`. The clone was blocked by the PC's permission check and was never run. To resume:

```powershell
cd C:\Users\admin\Downloads\Spotifolder; git clone --branch claude/project-thread-1l7ti4 https://github.com/cahmichan/spotifolder repo
# then copy the real .env into repo\
```

Then:

```bash
cargo clippy --manifest-path src-tauri/Cargo.toml --features desktop -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --lib
# A/B runs, ~60 s apart; stop if Spotify returns a rate limit / Retry-After
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- "Deftones" "Change (In the House of Flies)" 0.25 7
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- --no-sound "Deftones" "Change (In the House of Flies)" 0.25 7
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- "Deftones" - 0.25 7
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- --no-sound "Deftones" - 0.25 7
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- "Radiohead" "Weird Fishes/Arpeggi" 0.5 7
cargo run --release --manifest-path src-tauri/Cargo.toml --bin radio_cli -- --no-sound "Radiohead" "Weird Fishes/Arpeggi" 0.5 7
```

Things to watch in the results:
- Are the thresholds in `sound::adjust` too strict, leaving thin stations? `build()` already retries wider when the station has fewer than 15 tracks.
- Is the extra Last.fm latency on a cold cache acceptable? It's up to about 22 tag calls at 4 req/s.

## Open ideas for later steps

- Show per-track "why this song" (shared tags) in the Radio upcoming list.
- Reuse the tag fingerprints for the Explore view, so "sounds like" chips and the similar-artist graph share one cache.
