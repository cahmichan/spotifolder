# Spotifolder

Personal, minimal Spotify Premium player for Windows. Plays through the Spotify Web Playback SDK inside a Tauri WebView, with a cache-first local library, an app-owned queue, search and a Radio feature (track/artist seeds, Last.fm-assisted).

Stack: Tauri v2, Rust backend in `src-tauri/` (crate `spotifolder-core`, SQLite via rusqlite, reqwest, tokio), SolidJS + TypeScript frontend in `src/` built with Vite 7.

## Commands

```bash
npm ci                                                   # install
npm run dev                                              # browser layout preview only (Vite, 127.0.0.1:1421); cannot play or call Rust
npm start                                                # native dev app: tauri dev --features desktop
node --test tests/*.test.ts                              # frontend tests (Node built-in runner, Node >= 22.18)
cargo test --manifest-path src-tauri/Cargo.toml --lib    # Rust tests
npx tsc --noEmit                                         # typecheck
cargo check --manifest-path src-tauri/Cargo.toml         # Rust check (core lib + helper bins, no Tauri)
cargo check --manifest-path src-tauri/Cargo.toml --features desktop   # include the Tauri app (fails on a Linux host target)
cargo clippy --manifest-path src-tauri/Cargo.toml --features desktop --target x86_64-pc-windows-gnu -- -D warnings   # Tauri app from Linux: needs `rustup target add x86_64-pc-windows-gnu` and gcc-mingw-w64-x86-64
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run build                                            # tsc --noEmit && vite build -> dist/
npm run release                                          # Windows exe: tauri build --features desktop --no-bundle (LOCAL ONLY)
```

The `desktop` Cargo feature enables Tauri and the Windows-only crates; without it only the core library and the `*_check` / `radio_cli` binaries build. The `phase*_check` binaries talk to the user's real Spotify account or AppData DB — don't run them in cloud sessions.

## Folder map

- `src/` — frontend: `main.tsx` (shell), `library.tsx`, `radio.tsx`, `queue-actions.tsx`, `windows-settings.tsx`, `state.ts`, `player/sdk.ts` (Web Playback SDK), `dev-preview.ts` (dev-only fixture)
- `src-tauri/src/` — backend: `desktop.rs` (Tauri commands/window), `auth.rs`, `spotify/` (client, rate limits, scheduler), `radio/`, `library.rs`, `queue.rs`, `history.rs`, `lastfm.rs`, `db/` (migrations.sql), `bin/` (check/eval CLIs)
- `tests/` — Node test files for frontend logic
- `scripts/` — Windows PowerShell launch/package/eval scripts; `cloud-setup.sh` (cloud environment setup box) and `cloud-session-start.sh` (SessionStart hook: .env + npm ci)
- `spikes/` — Phase 0 feasibility spikes (historical)
- `baselines/`, `evidence/` — recorded verification artifacts; don't edit
- `docs/history/` — past phase results and handovers
- `PLAN.md` — product plan and phases; `ARCHITECTURE_REVIEW.md` — architecture review

## Environment variables

Read from `.env` at the repo root by `src-tauri/build.rs` and embedded at compile time with `env!()`, so Rust won't compile without them (copy `.env.example` to `.env`; placeholders work for builds and tests):

- `SPOTIFY_CLIENT_ID`
- `SPOTIFY_REDIRECT_URI`
- `LASTFM_API_KEY`

Never commit `.env`.

## Rules

- Don't read `docs/history/` unless asked.
- In `PLAN.md`, read only the phase/section relevant to the task (use its headings).
- Don't read `ARCHITECTURE_REVIEW.md` unless the task is architectural.
- Before finishing, run the frontend tests, the Rust tests and the typecheck.
- Windows `.exe` builds (`npm run release`, `scripts/package.ps1`) happen locally on Windows, not in the cloud. Linux sessions can't verify WebView2, Widevine playback or Windows integrations.
