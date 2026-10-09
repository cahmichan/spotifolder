# Phase 0a: Spotify playback feasibility

This is a vanilla TypeScript Tauri 2 spike, not the main SolidJS app. Shared Rust modules live in `../../src-tauri`. Sign-in uses the system browser with S256 PKCE. The refresh token is saved only to Windows Credential Manager (`spotifolder` / `refresh_token`); the access token stays in memory and is passed to the SDK on request.

## Run from the Spotifolder folder

```powershell
.\scripts\playback.ps1
```

First run compiles the debug binary and starts Vite. Click **Sign in with Spotify** and complete consent in the system browser. No login opens automatically. SDK connection does not transfer playback. Paste one to three Spotify track links and click **Transfer here & play** to move playback here.

The registered callback for this run is `http://127.0.0.1:8888/callback`. The dashboard rejected the plan's portless registration during setup. The spike therefore binds port 8888; it fails visibly if that port is occupied. This is an explicit setup adjustment, not the original ephemeral-port configuration. The root `.env` is ignored by Git and is loaded at compile time. After changing it, rebuild. No Spotify client secret is used.

## Release test

```powershell
cd spikes\phase0-playback
npm run release
cd ..\..
.\scripts\playback.ps1 -Release
```

There is no installer. The binary is `spikes/phase0-playback/src-tauri/target/release/spotifolder-playback-spike.exe`. Close the debug app before testing release. Both share the same Credential Manager token. Dev and release webview origins differ; passing debug alone is insufficient.

## Evidence

Events append to `%APPDATA%\spotifolder\logs\phase0-playback.jsonl`. The log records process-relative startup time, frontend first-paint time, SDK ready, state changes, CSP violations and command-to-next-state latency. Log rotation occurs at startup above 5 MB, keeping three backups. Never paste raw OAuth callbacks or tokens into logs.

Re-issue reports the requested offset and position and time to a playing event. It cannot measure an audible gap; record that separately. Likewise, an event after a command is not proof the command's effect is correct. Volume changes may not emit a playback-state event; test audibly. No autoplay bypass is enabled by default.

Use every row in PLAN.md §9 Phase 0a. Sustained full-track playback, gaps, phone transfer, media keys, minimize/hide, sleep/network recovery and release playback need live testing. No tray feature exists at this stage; hiding must be tested separately if available. The reconnect watchdog resumes from the last reported position; position drift during hidden/minimized playback needs measurement.

If Spotify rejects the WebView2 host, preserve the event evidence and apply the plan's fallback gate. Do not proceed to Phase 1 based on compilation or EME support alone.
