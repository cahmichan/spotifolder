# Search error display correction - 2026-10-08

The previous online search handler recognized only JavaScript Error instances. Native Tauri commands reject with a serialized AppError object containing kind and message. Converting that object to a string produced `[object Object]`, hiding the actual quota, authentication or network error. The local search handler had the same object conversion problem.

Both search handlers and the global error display now use one message formatter. It reads string messages from plain native objects, JavaScript Error instances and string rejections. Unknown or malformed errors show a readable fallback instead of leaking arbitrary object fields. URL redaction and the existing 300-character display limit apply consistently.

Verification: `node --test tests/error-message.test.ts` passed all four regression tests, covering native quota/retry details, normal JavaScript/string errors, malformed objects and redaction/length limits. TypeScript and the production frontend build passed. The native release and packaged executable hash are recorded in evidence/search-error-display-release.json. Rust and Spotify request/cooldown behavior are unchanged by this correction; the previous 51 Rust tests are historical evidence, not rerun here.

No Spotify or Last.fm requests were made during verification. The running app was left open; close it and reopen the root Spotifolder.exe to load this fix. Search can still return a genuine API error, but its message should now be readable. Live search success remains unverified.

The previous executable, frontend baseline and source receipt are retained in baselines/before-search-error-display-fix-20261008. The prior search/cooldown analysis remains in SEARCH_COOLDOWN_RESULTS.md.
