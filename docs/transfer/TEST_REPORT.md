# ZeroLog Music — Native Import & Export Test Report (`docs/transfer/TEST_REPORT.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Host:** `zl-build-lnx` (`x86_64` Linux)

---

## 1. Automated Transfer Crate & UI Test Results

| Crate / Target | Tests Passed | Failures | Key Invariants Verified |
| --- | ---: | ---: | --- |
| `transfer-core` (debug + `--release`) | **21** | **0** | Canonical `LibraryExport` v1.0, zero-secret assertion, 3-stage deterministic matcher, qualifier preservation (`live`/`acoustic`/`remix`/`sped-up`/`instrumental`/`music video`), **100% precision** on 250-item adversarial corpus, 100k match `< 5s` (`0.735 s` release), atomic `0o600` resumable journal, reconcile-before-retry, concurrent-edit pause, `WriteMode::Replace` confirmation guard, `429`/`401`/`403`/quota scheduler |
| `transfer-formats` (debug + `--release`) | **12** | **0** | Lossless JSON roundtrip + nesting guard, RFC 4180 CSV + OWASP formula-injection sanitization (`=`, `+`, `-`, `@`, `\t`, `\r`), M3U8 official-URL validation & protected-stream/SSRF rejection, Google Takeout ZIP/CSV/JSON traversal + symlink + zip-bomb rejection, `ring` PBKDF2+AES-256-GCM authenticated encryption, 100k JSON/CSV/M3U `< 2s` in release |
| `transfer-provider-api` | **3** | **0** | Transfer-only trait (zero playback), `MockTransferProvider` fault injection (`429`, `401`, `403`, `QuotaExhausted`, `LostWriteResponse` reconcile with 0 duplicates, `ConcurrentEdit`), 1k/10k/100k synthetic catalog |
| `transfer-spotify` | **3** | **0** | Feb 2026 `/v1/playlists/{id}/items` & `/v1/me/library` endpoints, `limit=50` pagination, `<= 100` URI batching (135 -> 100+35), base62 validation, `429 Retry-After`, single `401` refresh, `403` abort, `504` reconcile-before-retry |
| `transfer-youtube` | **5** | **0** | YouTube Data API v3 pagination & insert, ISO-8601 duration parsing, 50/100-unit daily quota estimator (`10k` tracks -> `>= 50` days insert-only), `403 quotaExceeded` vs `insufficientPermissions`, explicit opt-in labelled Liked Songs fallback requiring `user_confirmed: true` |
| `native-music-player` (Desktop Transfer UI + Isolation) | **22** | **0** | Lazy `transfer_workbench == None` at boot (`0 ms` startup overhead), `edition-core` / `edition-youtube-proposal` / `edition-spotify-proposal` `strings` isolation (`0` forbidden hits), `clippy -- -D warnings` (`0` warnings) |
| **Total** | **66** | **0** | |

---

## 2. Live Provider Transfer Tests (Gated)

| Route | Status | Reason |
| --- | :---: | --- |
| Spotify <-> YouTube live account migration | **BLOCKED (Gate T5 / G4)** | Requires Spotify Extended Quota Mode / Policy III.5 & III.11 written clarification and Google OAuth verification (`youtube` / `data-portability`) |
| Local JSON / CSV / M3U8 / Google Takeout offline import & export | **PASS** | 100% local, zero accounts, verified end-to-end in Rust tests & release binary |
