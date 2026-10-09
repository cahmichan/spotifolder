# Phase 0b: Radio feasibility

The CLI uses `src-tauri/src/bin/radio_cli.rs`, the shared Last.fm provider, Spotify scheduler and radio modules. It reads the refresh token saved by the playback spike; no token export is needed.

```powershell
# Verify Last.fm without a Spotify login:
.\scripts\radio.ps1 -CheckLastFm

# After signing into the playback spike:
.\scripts\radio.ps1 -Artist 'Radiohead' -Track 'Karma Police' -Adventurousness 0.2
.\scripts\radio.ps1 -Artist 'Radiohead' -Track 'Karma Police' -Adventurousness 0.8

# Artist seed:
.\scripts\radio.ps1 -Artist 'Radiohead' -Adventurousness 0.2
```

Replace those illustrative seeds with ten you know, covering mixed genres and two obscure seeds. A fixed random seed allows repeatable sampling; change `-RandomSeed` to inspect another sample. The station size may be below 25 if strict resolution/deduplication/seed constraints leave too few tracks. That is a gate failure, not silently filled with unrelated songs.

The ten songs supplied in this chat are saved in `seeds.json`. After Spotify login, run `.\scripts\radio-evaluation.ps1` for both slider settings on all ten, or use `-SeedIndex 0` for just the first seed. No seeds have been classified as obscure yet. The batch stops on the first error rather than continuing through account/rate-limit failures.

The provider throttles Last.fm to four requests/sec and caches replies for 30 days in `%APPDATA%\spotifolder\phase0-radio.sqlite`. Artist/track resolution is also cached. Candidate names are resolved to exact normalized Spotify artist IDs and titles; live/karaoke/tribute/instrumental/cover/acoustic substitutions are rejected unless requested by the source title. ISRC or artist/title deduplication and diversity sequencing follow PLAN.md §5.6.

Phase 0 starts with no imported library or play history (`known=0`, `unheard=1`). Familiar-library boosts and recency exclusions cannot be evaluated yet. Last.fm track.getSimilar does not supply listeners, so those candidates currently use zero unless also seen through an artist top-tracks response. This is recorded as a spike limitation, not a tested personalization claim.

Each run saves a station report under `%APPDATA%\spotifolder\radio-results\`. Reports contain resolution rate, request counts, duration, unresolved names and ordered tracks. `listening_rating` stays null until you rate the station. Cached reruns are warm, so don't describe their request counts as cold. SQLite is disposable Phase 0 data, separate from the future production schema.

Gate: top-30 resolution with confidence 1.0 ≥85%; zero duplicates; ≤60 Spotify calls per cold station; keep ≥15/25 tracks on ≥8/10 seeds. Run each seed at 0.2 and 0.8 and record the ratings in `spikes/phase0-results.md`.
