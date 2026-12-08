# ZeroLog Music — Offline Playback Verification & Security Test Report (`docs/offline/TEST_REPORT.md`)

**Date:** 2026-12-08 *(Wave 5A/5C Implementer Raw Fixture & Benchmark Evidence Captured on `zl-build-lnx` — Independent Verifier Sign-Off Pending; Zero Fabricated Results)*  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Operator / Owner:** Gian-Luca Luongo (ZeroLog, `info@zerolog.ch`)  
**Coupled Gates:** **`O1`–`O7`** ([`RELEASE_GATES.md`](RELEASE_GATES.md)) · **`G0`–`G8`**, **`T0`–`T7`**, **`A1`–`A11`** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md))  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`PROVIDER_CAPABILITIES.md`](PROVIDER_CAPABILITIES.md) · [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md) · [`COUNCIL.md`](COUNCIL.md) · [`BENCHMARKS.md`](BENCHMARKS.md)

> ### Verification Integrity & Independent Audit Policy
> 1. **Zero Fabricated Results:** No metric, test count, pass badge, or hardware run may be entered in this report without exact command output, commit SHA, profile, and environment metadata verified directly against raw logs.
> 2. **Independent Verification Required:** Before closing Gates **`O1`–`O4`**, an independent verifier (separate from the implementer) MUST inspect raw evidence and re-execute the test, fuzz, isolation, and benchmark commands recorded below.
> 3. **No Commercial Provider Media in Tests:** Only locally generated synthetic audio fixtures (`SYN-*`) and owner-authorized local files may be used prior to explicit written provider approval (`O5-S` / `O5-Y`). Never use real Spotify or YouTube media as test input.

---

## 1. Canonical Status Taxonomy (Verbatim per Owner Directive §13)

| Status Tag | Exact Meaning |
| :---: | --- |
| **`IMPLEMENTED`** | Code or design artifact exists in the repository, awaiting independent fixture/security/hardware verification. |
| **`VERIFIED WITH FIXTURES`** | Independently executed and passed using deterministic local/synthetic fixtures and raw captured evidence (NOT live provider media). |
| **`HARDWARE NOT TESTED`** | Requires physical hardware/OS unavailable on the headless CI host (reference iGPU, `1 GiB` QEMU/KVM or low-end Linux device, physical laptop/Android smartphone battery/AT session, or macOS/iOS host). |
| **`PROVIDER APPROVAL REQUIRED`** | Externally gated on explicit written authorization from Spotify (`O5-S`) or Google/YouTube (`O5-Y`) recorded in `policy/approval-registry.json`. |
| **`SENT`** | Outreach message dispatched via authenticated `info@zerolog.ch` sender with verified timestamp, recipient, subject, and Message-ID *(NOT permission)*. |
| **`BOUNCED`** | Outreach delivery failed/bounced; requires routing verification and re-assessment. |
| **`BLOCKED`** | Cannot proceed due to external dependency (provider permission, hardware gate, signing certificate, or owner release authorization `O7`/`G8`). |
| **`PENDING EXECUTION`** | Wave 5A/5C implementation or test run not yet executed as of this report timestamp. |

---

## 2. Raw Evidence Run Metadata Block *(Captured Wave 5A / 5C on `zl-build-lnx` — Independent QA Sign-Off Pending)*

```text
Verifier Role:        Wave 5C Implementation Sub-Agent (raw fixture & benchmark capture; Independent QA sign-off remains open in §5)
Verification Date:    2026-12-08 13:10 UTC
Git Commit SHA:       878e52c1530e2a3295d0cc57488a6900e5254575 + uncommitted Wave 5A/5C working tree
Git Branch / Clean:   feat/compliance-security-v021 (dirty working tree — not committed/pushed per task boundary)
Cargo Profile:        --release (opt-level=3, lto=thin, codegen-units=1, strip=symbols) + debug cargo test / clippy -D warnings
Host Platform:        ZL-BUILD-LNX · Linux 6.12.118+deb13-cloud-amd64 (Debian 13 x86_64) · Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz (32 logical CPUs) · 31 GiB RAM
Target Platforms:     Linux x86_64 (executed) | Android 16 arm64-v8a (host tests executed; physical device HARDWARE NOT TESTED) | Windows x86_64 (HARDWARE NOT TESTED) | macOS/iOS (UNSUPPORTED/NO HARDWARE)
Fixture Corpus:       Deterministic 48 kHz 16-bit stereo synthetic PCM WAV (30 s = 5,760,044 B, 88 x 64 KiB chunks), SyntheticFixtureProvider tracks (seeds 0x5A4C_4F46_0001..0004), 100,000-entry offline manifest, 100,000-track SQLite columnar library
Raw Artifact Paths:   zl-build-lnx:/tmp/offline-bench-core/bench-offline.{json,md}
                      zl-build-lnx:/tmp/offline-bench-multi/bench-offline.{json,md}
                      zl-build-lnx:/tmp/offline-bench-full/benchmark-post-offline-standard.{json,md}
                      zl-build-lnx:/tmp/zerolog-offline-{core,music-y,music-s,multi-gated}
Limitations:          Headless CI VM has no physical GPU (/dev/dri absent -> Gate A3 HARDWARE NOT TESTED), no QEMU/KVM 1 GiB VM soak (Gate A4 HARDWARE NOT TESTED), no hardware power meter (Gate A7 HARDWARE NOT TESTED), no manual screen-reader session (Gate A6 HARDWARE NOT TESTED), no macOS/iOS host, and commercial provider routes (O5-S/O5-Y/O6-S/O6-Y) remain strictly PROVIDER APPROVAL REQUIRED / BLOCKED.
```

---

## 3. Executive Verification Summary (`2026-12-08` — Wave 5A/5C Fixture & Benchmark Evidence Captured)

| Verification Area | Gate | Current Status (`2026-12-08`) | Notes / Next Step |
| --- | :---: | :---: | --- |
| **`docs/offline/` Specification & Council Design Suite (8 Files)** | **`O1`** | **`IMPLEMENTED`** | Complete architecture, policy citations (`2026-12-08`), `ZLOF` v1 security/DRM spec, Council review, benchmark protocol, test report, user guide, and additive `O1`–`O7` gates authored. |
| **`crates/music-offline` Core, Vault, Lifecycle & Scheduler** | **`O1`**, **`O2`** | **`VERIFIED WITH FIXTURES`** *(Implementer Run; Independent QA Pending)* | `20/20` integration tests pass (`edition-multi-gated` / workspace), `16/16` `edition-core`, `18/18` `edition-youtube-proposal`, `18/18` `edition-spotify-proposal`; `0` Clippy warnings (`-D warnings`). |
| **Native Downloads Swiss Console UI (`apps/desktop`)** | **`O1`** | **`VERIFIED WITH FIXTURES`** *(Implementer Run; Manual AT `HARDWARE NOT TESTED`)* | Lazy `offline_ui: Option<Box<OfflineUiState>> = None`, all 8 sections, `< 1,080 dp` rail collapse, WCAG `>= 3.0:1` / HC `>= 7.0:1` contrast unit tests, non-color-only origin badges, verbatim blocked-provider copy, interactive Synthetic Demo vault & destructive confirmation modal (`35/35` desktop tests pass, `10/10` Android host tests pass). |
| **Edition Isolation & Production Fail-Closed Negative Suite** | **`O3`** | **`VERIFIED WITH FIXTURES`** *(Implementer Run; `cargo deny`/`audit`/SBOM & Independent QA Pending)* | All 4 editions clippy-clean (`0` warnings); 3 invalid mutual-exclusion combinations rejected by `compile_error!`; release `strings -a` proves **`0`** forbidden cross-provider API/adapter/UI/extraction hits across `edition-core`, `Music Y`, and `Music S`; `transfer_ui` vault export exclusion verified. |
| **Low-Resource, Lazy-Startup & Pipeline Benchmarks (Linux Host)** | **`O4`** | **`VERIFIED WITH FIXTURES`** *(Linux Host)* / **`HARDWARE NOT TESTED`** *(iGPU, 1 GiB VM, Power)* | `--bench-offline` (`edition-core` & `edition-multi-gated`, 30 trials) & `--bench-full --trials 30 --tracks 100000` all `PASS`: idle `12.48–12.93 MiB`, 100k library `16.61 MiB`, 100k offline manifest `45.86–46.34 MiB`, playback+EQ `18.21 MiB`, idle CPU `0.00%`, AES-256-GCM `321.5–361.6 MiB/s` enc / `318.0–320.0 MiB/s` dec, write amp `1.00065×`, first playable frame `0.161–0.165 ms`. |
| **Physical iGPU `1,000 FPS`, `1 GiB` VM, Laptop/Android Device & Manual AT** | **`O4`**, **`A3`**, **`A4`**, **`A6`**, **`A9`** | **`HARDWARE NOT TESTED`** | Headless CI lacks physical iGPU, QEMU/KVM, power meter, macOS/iOS host, and screen-reader sessions. |
| **Live Spotify Offline Integration (`ZeroLog Music S`)** | **`O5-S`**, **`O6-S`** | **`PROVIDER APPROVAL REQUIRED`** | Strictly **`BLOCKED`** pending written Spotify authorization and approved SDK/interface specification. |
| **Live YouTube Music Offline Integration (`ZeroLog Music Y`)** | **`O5-Y`**, **`O6-Y`** | **`PROVIDER APPROVAL REQUIRED`** | Strictly **`BLOCKED`** pending written YouTube exception/partner authorization covering **both storage and offline playback**. |
| **Owner-Approved Release & Signing** | **`O7`**, **`G8`** | **`BLOCKED`** | Existing release-hold decision remains in force. |

---

## 4. Detailed Verification & Security Test Matrix

### 4.1 Encrypted Storage (`ZLOF` v1), Keyring & Plaintext Hygiene (`Gate O2`)

| Test ID | Verification Case | Exact Command / Harness | Expected Pass Criterion | Measured Result / Evidence | Status |
| :---: | --- | --- | --- | --- | :---: |
| **`OT-CRY-01`** | Streaming AES-256-GCM chunk round-trip (`64 KiB` chunks, 48 kHz WAV & synthetic streams) | `cargo test -p music-offline --test offline_suite` + `--bench-offline` | Decrypted stream matches original fixture bit-for-bit; chunk size `<= 65,536 B`. | `vault_streaming_aes256_gcm_roundtrip_and_zero_plaintext_on_disk` PASS; `--bench-offline` `5,760,044 B` -> `5,763,776 B` (`88` x `64 KiB` chunks), `roundtrip_exact_match=true`. | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-02`** | Unique 96-bit CSPRNG nonce generation & zero cross-account deduplication | `cargo test -p music-offline --test offline_suite vault_enforces_unique_nonces` | `0` duplicate nonces; distinct ciphertext per write & account scope. | `vault_enforces_unique_nonces_and_no_cross_account_deduplication` PASS (`0` duplicate nonces). | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-03`** | Corrupted, tampered & truncated container rejection **before** plaintext release (`TM-OFF-03`) | `cargo test -p music-offline --test offline_suite vault_rejects_tampered` | Single-bit flip in header, AAD, ciphertext, tag, chunk reorder, truncation, or trailing bytes fails before releasing plaintext. | `vault_rejects_tampered_ciphertext_header_aad_reordering_truncation_and_trailing_bytes` PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-04`** | Zero plaintext temp files during normal download, playback, cancel, and crash recovery (`TM-OFF-07`) | `cargo test -p music-offline --test offline_suite` + `--bench-offline` | Filesystem audit finds `0` plaintext audio files or leftover `.zlof.part` after cancel/recovery. | `coordinator_cancel_and_mid_stream_abort_leave_zero_part_residue` PASS; `--bench-offline` cancel (`n=20`) & crash recovery audits both report `0` `.part` and `0` plaintext temp files. | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-05`** | OS Keyring / Keystore binding & production mock rejection | `cargo test -p music-offline --test offline_suite vault_production_mode` | `VMK` isolated under `ch.zerolog.native-music-player.offline-vault`; production mode rejects mock key store and redacts `Debug`/`Display`. | `vault_production_mode_rejects_mock_keystore_and_redacts_key_debug` PASS; desktop `DesktopOsKeyringVaultKeyStore` wired under `os-keyring` feature. | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-06`** | Account & edition cryptographic isolation (`TM-OFF-05`) | `cargo test -p music-offline --test offline_suite` | Account B cannot list or decrypt Account A's `.zlof` container (AAD/scope hash mismatch). | `vault_rejects_tampered_ciphertext_header_aad_reordering_truncation_and_trailing_bytes` & `vault_enforces_unique_nonces_and_no_cross_account_deduplication` PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-CRY-07`** | Path traversal & symlink escape defense (`TM-OFF-04`) | `cargo test -p music-offline --test offline_suite vault_export_exclusion` | Untrusted IDs (`../../evil`, NUL bytes) rejected; planted symlinks inside vault root rejected. | `vault_export_exclusion_and_path_traversal_and_symlink_rejection` PASS. | **`VERIFIED WITH FIXTURES`** |

### 4.2 13-State Entitlement & Offline Lifecycle (`Gate O2`)

| Test ID | Verification Case | Exact Command / Harness | Expected Pass Criterion | Measured Result / Evidence | Status |
| :---: | --- | --- | --- | --- | :---: |
| **`OT-ENT-01`** | Full 13-state transition validation & `Verified != Playable` enforcement | `cargo test -p music-offline --test offline_suite lifecycle_verified` | All 13 states exercised; illegal shortcuts (`Downloading -> Playable`, `Verified` playback without authorization) rejected. | `lifecycle_verified_is_not_playable_and_clock_rollback_and_illegal_transitions` PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-ENT-02`** | Synthetic end-to-end lifecycle: download -> pause -> resume -> play -> expire -> rollback -> renew -> revoke -> wipe | `cargo test -p music-offline --test offline_suite full_e2e_synthetic` + desktop UI test | Deterministic clock verifies initial eligibility, pause/resume, expiry denial, online renewal, revocation wipe, and clean removal. | `full_e2e_synthetic_lifecycle_download_pause_resume_play_expire_rollback_renew_revoke_wipe` PASS; `offline_ui::tests::offline_ui_synthetic_demo_lifecycle_and_offline_mode_licence_enforcement` PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-ENT-03`** | Adversarial entitlement scenarios: clock rollback, revocation, Offline Mode licence preservation | `cargo test -p music-offline --test offline_suite` + `cargo test -p native-music-player` | Backward clock jump triggers `RefreshRequired`; expired items stay blocked even with Offline Mode ON; vault wipe preserves external Local Files. | `lifecycle_verified_is_not_playable_and_clock_rollback_and_illegal_transitions` & `offline_ui_synthetic_demo_lifecycle_and_offline_mode_licence_enforcement` PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-ENT-04`** | Production route isolation of synthetic entitlement authority (`TM-OFF-01`) | `cargo test -p music-offline --test offline_suite synthetic_fixture_provider` | `SyntheticFixtureProvider` unconditionally rejects commercial provider IDs (`spotify`, `youtube`, `ytmusic`, etc.). | `synthetic_fixture_provider_rejects_commercial_provider_ids` PASS. | **`VERIFIED WITH FIXTURES`** |

### 4.3 Scheduler, Disk Management, Concurrency & Fuzzing (`Gates O1`, `O2`, `O4`)

| Test ID | Verification Case | Exact Command / Harness | Expected Pass Criterion | Measured Result / Evidence | Status |
| :---: | --- | --- | --- | --- | :---: |
| **`OT-SCH-01`** | Bounded queues, `music-power` concurrency (`Eco`/`1 GiB` = 1, `Balanced` = 2, `Extreme` <= 4), `Retry-After` backoff, duplicate job dedup | `cargo test -p music-offline --test offline_suite scheduler power_profile` | Concurrency never exceeds profile cap; `Retry-After` honored; duplicate enqueue rejected; zero cross-account dedup. | `power_profile_integration_constraints_and_no_cross_account_dedup`, `scheduler_enforces_bounded_concurrency_duplicates_queue_cap_and_disk_full`, `scheduler_honors_retry_after_backoff_and_succeeds_on_retry` all PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-SCH-02`** | Disk-full (`ENOSPC`), configurable storage budget cap, crash recovery, and cancellation cleanup | `cargo test -p music-offline --test offline_suite manifest_crash` + `--bench-offline` | Graceful failure/pause on disk full; zero manifest corruption; `0` leaked `.part` files on cancel/crash. | `manifest_crash_recovery_corruption_detection_and_zero_secret_guard` PASS; `--bench-offline` crash recovery `0.340–0.386 ms` (`2` orphan files removed, `1` Downloading->Paused, `0` remaining `.part`). | **`VERIFIED WITH FIXTURES`** |
| **`OT-FUZ-01`** | Fuzz / property testing on `ZLOF` v1 container parser, manifest deserializer, and untrusted metadata/path sanitizer | `cargo fuzz` / `proptest` harness | `0` panics, `0` OOM allocations, `0` unbounded reads on arbitrary/malformed inputs. | Deterministic malformed/corrupted container & manifest tests pass; dedicated `cargo fuzz` target run not yet executed. | **`PENDING EXECUTION`** |

### 4.4 Edition Isolation, Fail-Closed Negatives, Transfer Exclusion & Supply Chain (`Gate O3`)

| Test ID | Verification Case | Exact Command / Harness | Expected Pass Criterion | Measured Result / Evidence | Status |
| :---: | --- | --- | --- | --- | :---: |
| **`OT-ISO-01`** | 4-edition Cargo feature graph & `compile_error!` mutual-exclusion guards | `cargo clippy -p native-music-player --all-targets --no-default-features --features <ed> -- -D warnings` + 3 invalid combinations | All 4 valid editions compile & pass Clippy (`0` warnings); invalid combinations (`core+spotify`, `core+youtube`, `youtube+spotify`) rejected by `compile_error!`. | All 4 valid editions passed `clippy -- -D warnings` (`0` warnings) & built `--release` ELF binaries (`23–24 MiB`); all 3 invalid combinations failed compilation with `compile_error!`. | **`VERIFIED WITH FIXTURES`** |
| **`OT-ISO-02`** | Release binary string isolation (`strings -a`) | `strings -a /tmp/zerolog-offline-{core,music-y,music-s} \| grep -E ... \| wc -l` | `0` forbidden cross-provider API/adapter/UI/extraction hits across `edition-core`, `Music Y`, and `Music S`. | `edition-core`: **`0`** hits (`23 MiB` ELF); `edition-youtube-proposal` (`Music Y`): **`0`** Spotify/extraction hits (`23 MiB` ELF); `edition-spotify-proposal` (`Music S`): **`0`** YouTube/IFrame/Edge/extraction hits (`23 MiB` ELF). | **`VERIFIED WITH FIXTURES`** |
| **`OT-ISO-03`** | Production fail-closed negative tests (env vars, config overrides, Premium claims, adapter stubs) & zero egress | `cargo test -p music-offline` across all 4 editions | Untrusted hints/flags never activate commercial routes; `SpotifyApprovedOfflineAdapter` & `YouTubeApprovedPartnerAdapter` strictly fail closed with zero vault/key side effects; `music-offline` forbids HTTP/network deps at compile time. | `capability_policy_fails_closed_on_missing_ambiguous_partial_and_untrusted_hints`, `spotify_approved_offline_adapter_strictly_fails_closed`, `youtube_approved_partner_adapter_strictly_fails_closed`, `coordinator_blocks_{spotify,youtube}_adapter_with_zero_vault_or_key_side_effects` all PASS. | **`VERIFIED WITH FIXTURES`** |
| **`OT-ISO-04`** | `transfer-*` vault exclusion & diagnostics redaction (`TM-OFF-06`, `TM-OFF-09`) | `cargo test -p native-music-player transfer_workbench_blocks_protected_offline_vault` + `cargo test -p music-offline redaction` | Transfer export/import (`JSON`/`CSV`/`M3U8`) blocks all `.zlof` / `offline-vault` / `.zerolog-no-export` paths; diagnostics scrub PII/tokens/keys. | `transfer_ui::tests::transfer_workbench_blocks_protected_offline_vault_export_and_import` PASS; `redaction_scrubs_usernames_home_paths_tokens_keys_and_credentialed_urls` PASS; `--bench-offline` `export_exclusion_guard_blocked=true`. | **`VERIFIED WITH FIXTURES`** |
| **`OT-SUP-01`** | Workspace tests, Android host tests, Clippy (`-D warnings`), `cargo deny`, `cargo audit`, CycloneDX 1.5 SBOM refresh | `cargo clippy --workspace --exclude native-music-player-android --all-targets -- -D warnings && cargo test --workspace --exclude native-music-player-android && cargo test -p native-music-player-android --no-default-features --features multi-service` | `0` warnings, `0` failures, `0` advisories, updated `sbom/sbom.cdx.json`. | **Clippy:** `0` warnings (workspace + all 4 desktop editions). **Tests:** **`310 passed, 0 failed`** (workspace: `music-offline` 20, `music-power` 21, `music-sdk` 15, `native-music-player` 35, `nmp-audio` 27, `nmp-auth` 24, `nmp-core` 15, `nmp-gpu` 18, `nmp-platform` 20, `nmp-providers` 52, `nmp-storage` 8, `nmp-test-support` 4, `nmp-ui` 6, `transfer-core` 21, `transfer-formats` 13, `transfer-provider-api` 3, `transfer-spotify` 3, `transfer-youtube` 5) + **`10 passed, 0 failed`** (`native-music-player-android` host) = **`320 passed, 0 failed`**. `cargo deny` / `cargo audit` / post-`aes-gcm` SBOM refresh pending. | **`IN_PROGRESS`** *(Tests & Clippy `VERIFIED WITH FIXTURES`; `deny`/`audit`/SBOM refresh pending)* |

### 4.5 Low-Resource & Offline Pipeline Benchmarks (`Gate O4` — Raw `zl-build-lnx` Release Measurements, `2026-12-08`)

#### A. Three-Way Lazy-Init Startup, Memory & Idle CPU (`--bench-offline` + `--bench-full --trials 30 --tracks 100000`)

| Bench ID | Metric | Target / Budget | Pre-Offline Baseline (`v2.1.0`) | `edition-core` (`--bench-offline`, `n=30`) | `edition-multi-gated` (`--bench-offline`, `n=30`) | `edition-multi-gated` (`--bench-full 100k`, `n=30`) | Status |
| :---: | --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`OB-START`** | Warm startup median `[95% CI]` / p95 (Cold) | Within noise vs baseline (`<= 100 ms`) | `23.89 ms` `[23.65–24.86]`, p95 `34.41 ms` (`40.24 ms`) | **`24.37 ms`** `[23.61–24.64]`, p95 `28.17 ms` (`26.10 ms`) | **`24.84 ms`** `[23.34–25.25]`, p95 `29.65 ms` (`28.40 ms`) | **`24.77 ms`** `[23.60–26.16]`, p95 `34.25 ms` (`24.44 ms`) | **`VERIFIED WITH FIXTURES`** |
| **`OB-RAM-IDLE`** | Idle RSS / PSS / PrivDirty (`offline_ui == None`) | **`<= 30 MiB`** | `12.68 / 9.54 / 8.15 MiB` | **`12.48 / 9.18 / 7.69 MiB`** | **`12.87 / 9.56 / 8.00 MiB`** | **`12.93 MiB`** RSS | **`VERIFIED WITH FIXTURES`** |
| **`OB-RAM-INIT`** | Initialized Empty Vault (`OfflineUiState::new` + Frame 0) | Lazy on first open | N/A | Init `1.16 ms` · F0 `2.98 ms` · `13.78 MiB` RSS (`11.73` PSS) | Init `1.76 ms` · F0 `5.19 ms` · `14.17 MiB` RSS (`12.13` PSS) | N/A (`offline_ui == None`) | **`VERIFIED WITH FIXTURES`** |
| **`OB-RAM-100K`** | Populated 100k Steady-State RSS / PSS / PrivDirty | **`<= 60 MiB`** | `16.00 / 13.91 / 7.50 MiB` *(100k SQLite library)* | **`45.86 / 43.81 / 43.61 MiB`** *(100k offline manifest, `152 B`/entry)* | **`46.34 / 44.30 / 44.10 MiB`** *(100k offline manifest, `152 B`/entry)* | **`16.61 / 14.45 / 14.24 MiB`** *(100k SQLite library)* | **`VERIFIED WITH FIXTURES`** |
| **`OB-RAM-PLAY`** | Active Playback + 10-Band EQ RSS / HWM | **`<= 100 MiB`** | `17.58 MiB` (HWM `17.58`) | N/A *(measured in `--bench-full`)* | N/A *(measured in `--bench-full`)* | **`18.21 MiB`** (HWM `18.21`, EQ `297.1×` RT) | **`VERIFIED WITH FIXTURES`** |
| **`OB-CPU`** | Idle CPU & All-Thread Wakeups (`/proc/self/task/*`) | **`<= 0.1%` CPU**, `0 Hz` idle | `0.00%` · `1.0 ctx/s` (`1` thread) | **`0.00%`** · `0.5 ctx/s` (`1` thread) | **`0.00%`** · `0.5 ctx/s` (`1` thread) | **`0.00%`** · `1.0 ctx/s` (`1` thread) | **`VERIFIED WITH FIXTURES`** |
| **`OB-UI`** | 100k UI Frame Time (`1920×1080`, `show_rows`) | **`<= 1.0 ms` p95** | `0.218 ms` med / `0.625 ms` p95 | **`0.277 ms`** med / **`0.397 ms`** p95 (`Downloads`) | **`0.299 ms`** med / **`0.375 ms`** p95 (`Downloads`) | **`0.216 ms`** med / **`0.687 ms`** p95 (`Library`) | **`VERIFIED WITH FIXTURES`** |

#### B. Synthetic `48 kHz` Stereo WAV `ZLOF` v1 Pipeline, Paged 100k Manifest & Reliability (`OB-01`..`OB-08`)

| Bench ID | Workload (`zl-build-lnx`, `--release`) | `edition-core` Measured | `edition-multi-gated` Measured | Target / Budget | Status |
| :---: | --- | --- | --- | :---: | :---: |
| **`OB-01/02-ENC`** | Streaming AES-256-GCM Encrypt (`64 KiB` chunks, `5,760,044 B` -> `5,763,776 B`, `88` chunks) | **`321.5 MiB/s`** (`17.09 ms`) | **`361.6 MiB/s`** (`15.19 ms`) | Hardware baseline | **`VERIFIED WITH FIXTURES`** |
| **`OB-01-DEC`** | Streaming AES-256-GCM Decrypt + Tag Verify (exact bit-for-bit match `true`) | **`318.0 MiB/s`** (`17.27 ms`) | **`320.0 MiB/s`** (`17.17 ms`) | `>= 30 MiB/s` | **`VERIFIED WITH FIXTURES`** |
| **`OB-02-WA`** | Write Amplification Ratio & Peak Pipeline RSS / PSS / HWM | **`1.00065×`** · `19.57 / 17.52 / 24.60 MiB` (`109.98%` CPU burst) | **`1.00065×`** · `19.90 / 17.86 / 24.77 MiB` (`85.89%` CPU burst) | `<= 1.05×`, `<= 60 MiB` | **`VERIFIED WITH FIXTURES`** |
| **`OB-03`** | First Playable Frame (`authorize_playback()` -> Chunk 0 AEAD -> Symphonia PCM, `n = 30`, `2,304` samples) | **`0.161 ms`** `[0.151–0.164]`, p95 **`0.280 ms`** | **`0.165 ms`** `[0.162–0.172]`, p95 **`0.206 ms`** | `<= 25 ms` median | **`VERIFIED WITH FIXTURES`** |
| **`OB-05`** | Mid-Transfer Cancel Cleanup (`n = 20`) + Pause->Resume->Cancel | Med **`0.306 ms`** / p95 **`0.424 ms`** · `0` `.part`, `0` plaintext | Med **`0.357 ms`** / p95 **`0.487 ms`** · `0` `.part`, `0` plaintext | `<= 50 ms` p95, `0` residue | **`VERIFIED WITH FIXTURES`** |
| **`OB-06`** | Crash Recovery (`recover_interrupted_writes`) + SHA-256 Manifest Reload | **`0.386 ms`** · `2` orphans removed · `1` reconciled -> `Paused` · `0` residue | **`0.340 ms`** · `2` orphans removed · `1` reconciled -> `Paused` · `0` residue | `0` corrupt, `0` residue | **`VERIFIED WITH FIXTURES`** |
| **`OB-08-PAGE`** | 100k Offline Manifest Paged Query (`list_page`, limit=100, `n = 50`) & O(1) `stats()` | Populate `141.1 ms` · Med **`1.429 ms`** / p95 `1.773 ms` · `stats()` `3.2 µs` | Populate `136.8 ms` · Med **`1.753 ms`** / p95 `2.218 ms` · `stats()` `3.1 µs` | Bounded slice, `<= 60 MiB` | **`VERIFIED WITH FIXTURES`** |

### 4.6 Cross-Platform, Physical Hardware & Commercial Provider Matrix

| Target / Route | Verification Scope | Current Status (`2026-12-08`) | Exact Limitation / Blocking Condition |
| --- | --- | :---: | --- |
| **Linux `x86_64` (CI Host `zl-build-lnx`)** | Build (4 editions), unit/integration tests (`310` workspace + `10` Android host), `strings -a` isolation (`0` hits), native RSS/CPU/pipeline benchmarks | **`VERIFIED WITH FIXTURES`** *(Implementer Run; Independent QA Pending)* | Headless CPU & local synthetic fixtures only (no physical GPU, QEMU/KVM, or power meter). |
| **Windows `x86_64` (`cargo xwin` / Native)** | Compile check + native Credential Manager / UI / offline tests on physical Windows laptop | **`PENDING EXECUTION` (compile) / `HARDWARE NOT TESTED` (native laptop)** | Cross-compile check on Linux CI; real Credential Manager, Narrator/NVDA, iGPU, and battery tests require owner Windows laptop. |
| **Android 16 (`arm64-v8a`, API 36, 16 KB)** | Compile/APK check + real smartphone Keystore TEE, `48 dp`, TalkBack, Wi-Fi-only, battery | **`PENDING EXECUTION` (compile) / `HARDWARE NOT TESTED` (physical phone)** | Build/static audit on CI; real Android Keystore hardware-backed test and TalkBack require physical Android 16 phone. |
| **macOS / iOS** | Keychain, VoiceOver, App Remote SDK investigation | **`HARDWARE NOT TESTED`** *(No macOS/iOS toolchain or Apple hardware on CI host)* | Explicitly labeled unsupported/untested in CI until Apple toolchain & hardware are available. |
| **Whole-System `1 GiB` Linux VM + 60-Min Soak (`Gate A4`)** | End-to-end `1,024 MiB` total RAM with `music-offline` enabled | **`HARDWARE NOT TESTED`** | `qemu-system-x86_64` absent on `zl-build-lnx`; requires QEMU/KVM runner or physical `1 GiB` device. |
| **Physical Reference iGPU `>= 1,000 FPS` (`Gate A3`)** | Windowed `GpuCompletedPresent >= 60 s × 5` with Downloads UI compiled | **`HARDWARE NOT TESTED`** *(Gate `A3` **`BLOCKED`**)* | Headless CI server has no `/dev/dri` physical GPU. |
| **Spotify Live Offline Playback (`ZeroLog Music S`)** | End-to-end authorized Premium Conditional Downloads / App Remote SDK | **`PROVIDER APPROVAL REQUIRED`** *(Gate `O5-S` / `O6-S` **`BLOCKED`**)* | Zero written Spotify authorization; real Spotify media MUST NOT be used in tests. |
| **YouTube Music Live Offline Playback (`ZeroLog Music Y`)** | End-to-end authorized III.E.1 storage + offline playback partner route | **`PROVIDER APPROVAL REQUIRED`** *(Gate `O5-Y` / `O6-Y` **`BLOCKED`**)* | Zero written YouTube authorization covering both storage and offline playback; real YouTube media MUST NOT be used in tests. |

---

## 5. Independent Verifier Sign-Off Block *(Complete Only After Raw Evidence Review)*

```text
Independent Verifier:     [Name / Agent Role — MUST NOT be Wave 5A/5C implementer]
Date:                     [YYYY-MM-DD]
Raw Evidence Inspected:   [ ] cargo test / clippy logs   [ ] strings -a isolation logs
                          [ ] fuzz / corruption logs     [ ] A/B/C benchmark JSON
                          [ ] zero-egress & redaction    [ ] SBOM / cargo audit / deny
Gate Recommendation:      O1: [PENDING]  O2: [PENDING]  O3: [PENDING]  O4: [PENDING/HW OPEN]
                          O5-S: PROVIDER APPROVAL REQUIRED   O5-Y: PROVIDER APPROVAL REQUIRED
                          O6-S: BLOCKED                      O6-Y: BLOCKED
                          O7:   BLOCKED (Release Hold Unchanged)
```
