# WebView2 Widevine probe

Checks whether the installed WebView2 runtime can provide the Widevine CDM that the
Spotify Web Playback SDK needs. It contacts no Spotify server. It only asks EME for the
key system and makes the CDM generate a license challenge from a dummy PSSH.

## Run

Put these three files next to `probe.ps1`. They come from the `Microsoft.Web.WebView2`
NuGet package, and any app that ships WebView2 (e.g. the Teams add-in) also has them:

- `Microsoft.Web.WebView2.Core.dll`
- `Microsoft.Web.WebView2.WinForms.dll`
- `WebView2Loader.dll` (x64 native)

```bash
powershell.exe -NoProfile -STA -ExecutionPolicy Bypass -File probe.ps1
```

## Result on this machine (2026-10-07, WebView2 runtime 154.0.4258.53, Win 11 x64)

| Check | Result |
|---|---|
| `isSecureContext` (https://probe.localhost virtual host) | true |
| `com.widevine.alpha`, robustness "" | supported |
| `com.widevine.alpha`, `SW_SECURE_CRYPTO` (L3) | supported |
| `com.widevine.alpha`, `SW_SECURE_DECODE` / `HW_SECURE_ALL` | not supported |
| `com.microsoft.playready.recommendation` | supported |
| `createMediaKeys` + `generateRequest` | `license-request` message (2 bytes = service-certificate request, the normal first step) |
| Bundled CDM | `EdgeWebView\Application\154.0.4258.53\WidevineCdm`, v4.10.3050.1 |

So the CDM loads and runs in WebView2. This probe **does not** show that Spotify's license
server accepts this CDM/host combination. Only the Phase 0 spike, which plays a real track, can show that.
