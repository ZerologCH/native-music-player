# ZeroLog Music — Offline Storage Security, Cryptography & DRM Boundary (`docs/offline/SECURITY_AND_DRM.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Operator / Security Contact:** Gian-Luca Luongo (ZeroLog — natural person, Dorfstrasse 77, 5430 Wettingen, Switzerland; `info@zerolog.ch`)  
**Parent Threat Model:** [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) · [`SECURITY.md`](../../SECURITY.md) · [`PRIVACY.md`](../../PRIVACY.md)  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`PROVIDER_CAPABILITIES.md`](PROVIDER_CAPABILITIES.md) · [`TEST_REPORT.md`](TEST_REPORT.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md)

> ### Core Security & DRM Principle
> 1. **ZeroLog `ZLOF` v1 encryption applies strictly to owner-authorized local assets and synthetic test fixtures** (and may only supplement an authorized commercial provider's storage if explicitly permitted in writing by that provider).
> 2. **Strict Provider DRM Boundary:** ZeroLog Music NEVER intercepts, extracts, exports, reconstructs, or replaces commercial provider DRM keys or protected audio streams, and NEVER exposes a recording, transcoding, or audio-export interface for protected content.
> 3. **Honest Platform Limitations:** Local encryption mitigates casual file inspection, accidental transfer/backup leakage, and cross-account/edition mixing — it does **not** defend against a fully compromised OS/rooted device and does **not** guarantee physical block-level forensic deletion on SSDs/flash media.

---

## 1. Cryptographic Design: `ZLOF` v1 Streaming Chunked Vault (Local & Synthetic Only)

All cryptographic primitives MUST use vetted, reviewed Rust/platform implementations already aligned with `deny.toml` (`ring` or audited RustCrypto `aes-gcm` + `hkdf` + `sha2` + OS CSPRNG via `getrandom`/`OsRng` + `zeroize`). **Zero custom ciphers, zero custom AEAD modes, and zero hand-rolled key schedules are permitted.**

### 1.1 Binary Container Specification (`ZLOF` v1)

Each vaulted object is stored under an opaque UUID filename (`<object_uuid>.zlof`) with zero user-supplied metadata in the filesystem path.

```text
+======================================================================================+
|                          ZLOF v1 Authenticated Header (Fixed + Bounded)              |
+--------------------------------------------------------------------------------------+
| [0..4]    magic:          [u8; 4]   = b"ZLOF"                                        |
| [4..6]    format_version: u16 (BE)  = 1                                              |
| [6..8]    cipher_suite:   u16 (BE)  = 0x0001 (AES-256-GCM + HKDF-SHA256)             |
| [8..12]   chunk_size:     u32 (BE)  <= 65_536 bytes (64 KiB hard ceiling)            |
| [12..20]  total_chunks:   u64 (BE)  (exact count of encrypted chunks)                |
| [20..28]  plaintext_len:  u64 (BE)  (total authenticated plaintext byte length)      |
| [28..44]  object_id:      [u8; 16]  (UUID v4 bytes)                                  |
| [44..76]  object_salt:    [u8; 32]  (fresh OS CSPRNG per write/redownload)           |
| [76..84]  nonce_prefix:   [u8; 8]   (fresh OS CSPRNG 64-bit per-object prefix)       |
| [84..88]  codec_tag:      u32 (BE)  (enum: PCM / FLAC / OGG / MP3 / AAC / WAV)       |
| [88..100] header_nonce:   [u8; 12]  (nonce_prefix || 0xFFFF_FFFF reserved sentinel)  |
| [100..116] header_tag:    [u8; 16]  (AES-256-GCM tag authenticating header bytes     |
|                                      [0..88] + external scope AAD)                   |
+======================================================================================+
|                          Encrypted Chunk Stream (0 .. total_chunks - 1)              |
+--------------------------------------------------------------------------------------+
| For each chunk i in 0..total_chunks:                                                 |
|   chunk_len:      u32 (BE)          (1..=chunk_size; validated against plaintext_len)|
|   ciphertext:     [u8; chunk_len]   (AES-256-GCM encrypted audio bytes)              |
|   auth_tag:       [u8; 16]          (AES-256-GCM 128-bit authentication tag)         |
+======================================================================================+
```

### 1.2 Key Hierarchy, Separation & Nonce Uniqueness

| Key / Value | Generation & Storage | Derivation / Scope Binding | Lifecycle & Zeroization |
| --- | --- | --- | --- |
| **Vault Master Key (`VMK`, 256-bit)** | Generated via OS CSPRNG (`getrandom`). Stored exclusively in OS Keyring / Android Keystore under dedicated namespace `offline-vault:<edition>:<provider>:<account>` — **strictly separate** from OAuth tokens (`<provider>:<account>`) and transfer tokens (`transfer:<provider>:<account>`). | Scoped per `(edition_id, provider_id, account_id)`. Switching accounts uses a distinct `VMK`; never shared across editions or accounts. | Held in `Zeroizing<[u8; 32]>` only while coordinator is active; zeroized on drop, account switch, logout, or revocation. |
| **Per-Object Content Encryption Key (`CEK`, 256-bit)** | Never persisted on disk. Derived on demand via `HKDF-SHA256(ikm = VMK, salt = object_salt, info = "zerolog-zlof-v1-cek" \|\| edition_id \|\| provider_id \|\| account_id \|\| object_id)`. | Unique per object AND per write/redownload because `object_salt` is freshly drawn from OS CSPRNG every time a container is created. | Derived strictly in RAM into `Zeroizing<[u8; 32]>` and zeroized immediately when the reader/writer closes. |
| **Per-Chunk Nonce (96-bit)** | Constructed as `nonce_prefix (64-bit random) \|\| (chunk_index as u32).to_be_bytes()`. Header uses sentinel `0xFFFF_FFFF`; data chunks are restricted to `chunk_index < 0xFFFF_FFFF` (`<= 2^32 - 1` chunks, i.e., `~256 TiB` max). | Guarantees **mathematical nonce uniqueness** per `(CEK, chunk_index)` with zero risk of counter rollback reuse, because any overwrite or retry generates a fresh `object_salt` (new `CEK`) and fresh `nonce_prefix`. | Nonce prefix is authenticated inside header AAD; duplicate or out-of-range chunk indices are rejected immediately. |
| **Associated Authenticated Data (`AAD`)** | Chunk AAD = `"ZLOF-v1-CHUNK" \|\| cipher_suite \|\| edition_id \|\| provider_id \|\| account_id \|\| object_id \|\| chunk_index \|\| total_chunks \|\| is_final_chunk \|\| chunk_len`. Header AAD = `"ZLOF-v1-HDR" \|\| edition_id \|\| provider_id \|\| account_id \|\| header[0..88]`. | Cryptographically defeats chunk reordering, chunk deletion, stream truncation, splicing chunks from another track, and moving `.zlof` containers across accounts or editions. | Verified **before** a single decrypted byte is returned to the caller or Symphonia decoder. |

### 1.3 Streaming Decryption & Zero Plaintext Temp Files
1. **Bounded Chunk Size (`<= 64 KiB`):** Both writer and reader allocate fixed, small buffers (`<= 64 KiB` plaintext + `16 B` tag), keeping active memory within the `1 GiB` RAM budget (`<= 100 MiB` playback).
2. **Verify-Before-Consume:** Every chunk's AES-256-GCM tag is verified prior to returning plaintext bytes to `nmp-audio` (Symphonia streaming `MediaSource` adapter). On any tag mismatch, truncated read, or unexpected EOF before `total_chunks`, the plaintext buffer is zeroized immediately, playback halts cleanly, and the item transitions to `OfflineItemState::Failed (Corrupted)`.
3. **Zero Plaintext Temp Files:** Neither downloads nor playback ever write unencrypted audio to `/tmp`, `%TEMP%`, app cache, or removable media. Atomic staging writes **encrypted** chunks to `<uuid>.zlof.part`, runs `sync_all()`, and atomically renames to `<uuid>.zlof` only after all chunks and the authenticated header are finalized.
4. **No Secret or Credential Logging:** `VMK`, `CEK`, nonces, OAuth tokens, and any content URLs containing signed query parameters or credentials are wrapped in redacted types (`SecretString` / `Zeroizing`) and scrubbed by diagnostics/log redaction tests.

---

## 2. OS Keyring / Android Keystore Policy & Production Mock Rejection

| Platform | Authorized Vault Key Storage Backend | Access Control & Backup Policy | Behavior When Keystore Unavailable |
| --- | --- | --- | --- |
| **Windows 10/11 (`x64` / `ARM64`)** | Windows Credential Manager (`keyring` 3.6 `windows-native`), edition-scoped service (`ch.zerolog.music.{core,s,y}` / `ch.zerolog.native-music-player`), key `offline-vault:<edition>:<provider>:<account>`. | Per-user DPAPI-protected credential store; vault directory `%LOCALAPPDATA%\ZeroLog\<Edition>\offline_vault` inherits strict per-user ACL. | **Fail closed:** Refuse persistent encrypted vault creation; never fall back to plaintext key files or insecure mock store. |
| **Linux (`x64` / `ARM64`)** | Freedesktop Secret Service (`libsecret`) / KWallet via `keyring` 3.6 (`sync-secret-service`). | Vault directory `$XDG_DATA_HOME/zerolog-native-music-player/offline_vault` created with mode **`0700`**; `.zlof` containers, manifest SQLite DB, and journal files created with mode **`0600`**. | **Fail closed for persistent vault:** If no Secret Service daemon exists (e.g., minimal headless server), persistent vault writes are refused with a clear recoverable error rather than writing a plaintext key file or mock store. *(In-memory test-only mock keystore is compile-time gated to `cfg(test)`.)* |
| **Android 16 (API 36, `arm64-v8a`)** | **Android Keystore** (`AES-256-GCM`, hardware-backed TEE/StrongBox where available, distinct alias `zerolog_music_offline_vmk_aes256` separate from OAuth alias `zerolog_music_token_aes256`) wrapping the per-scope `VMK` with AAD (`edition:provider:account`) into app-private `sec_offline_vmk_<hash>.enc`. | Stored strictly inside `Context.getFilesDir()/offline_vault` with `android:allowBackup="false"`, `.nomedia` sentinel (excluded from MediaStore indexing), and excluded from Android Auto Backup / cloud sync rules. | **Fail closed:** If Android Keystore encryption/decryption fails, return explicit error; **zero plaintext fallback**. |
| **macOS / iOS** *(Toolchain/hardware dependent — currently `HARDWARE NOT TESTED`)* | Apple Keychain (`apple-native`) with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (non-migrating, excluded from iCloud Keychain sync). | App-private `Application Support` directory with `NSURLIsExcludedFromBackupKey = true` (excluded from Time Machine / iCloud backups). | **Fail closed:** Zero plaintext fallback. |

- **Production Mock Rejection:** Any insecure in-memory or static-key mock store MUST be restricted to `#[cfg(test)]` (or an explicit non-production `test-insecure-keystore` feature that triggers `compile_error!` when built with release/production edition flags). Runtime startup checks also assert `keystore.is_production_backed() == true` before opening a persistent vault.
- **No Central Key Escrow:** ZeroLog never transmits, backs up, or escrows vault keys or OAuth tokens to ZeroLog servers or any third party.

---

## 3. Strict Provider DRM Boundary (Commercial Streaming Services)

If Spotify (`O5-S`) or YouTube Music (`O5-Y`) grants written authorization in the future, the following security invariants are non-negotiable:

1. **Provider-Mandated DRM & Storage Only:** Use **only** the DRM system (e.g., Widevine, PlayReady, FairPlay, or proprietary provider SDK vault), device-binding rules, license servers, and playback components mandated by the written provider specification.
2. **No Interception or Key Extraction:** ZeroLog MUST NEVER hook, dump, reconstruct, extract, export, or replace provider DRM keys, license blobs, or decrypted audio frames.
3. **No Supplementary Re-Encryption Without Permission:** ZeroLog's `ZLOF` v1 container MUST NOT wrap or ingest protected provider audio bytes unless explicitly authorized in writing by the provider as an approved design.
4. **No Decoded Audio Export / Recording Boundary:** Protected audio MUST be decrypted solely inside the approved playback boundary; ZeroLog MUST NOT attach local DSP/EQ taps, PCM recorders, loopback capture sinks, or file export hooks to protected provider playback (`PlaybackDomain::Spotify` and `PlaybackDomain::YouTube` already hard-block local DSP).
5. **No Official-Client File Harvesting:** ZeroLog MUST NEVER read, index, copy, or decrypt cached/offline files belonging to official Spotify or YouTube Music desktop/mobile apps.

---

## 4. Extended Offline Threat Model (`TM-OFF-01` – `TM-OFF-14`)

This table extends [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) with every offline-specific threat category required by Section 9 of the Owner Directive:

| Threat ID | Threat Category | Attack / Failure Scenario | Mandatory Mitigations & Controls | Required Verification (Gate `O2`/`O3`) |
| :---: | --- | --- | --- | --- |
| **`TM-OFF-01`** | **Unauthorised Route Activation** | Attacker or user sets env var, edits prefs JSON, supplies custom API key, or passes synthetic test credentials to activate Spotify/YouTube offline downloads. | Compile-time edition isolation + fail-closed `OfflineCapability` check requiring verified `approval-registry.json` documentary scope; `SyntheticEntitlementAuthority` rejects live provider IDs; zero env/config overrides. | Negative tests attempting env/config/test-cred activation on Spotify & YouTube (`MUST FAIL CLOSED`). |
| **`TM-OFF-02`** | **Key / Nonce Misuse** | Nonce reuse under the same AES-256-GCM key during retry, overwrite, or concurrent writes destroys confidentiality and authentication. | Fresh 256-bit `object_salt` (unique HKDF `CEK`) + fresh 64-bit `nonce_prefix` per container write; strictly monotonic `chunk_index` in nonce low 32 bits; AAD binds scope + object + chunk index. | Unit & property tests proving distinct salts/nonces across retries/re-downloads and rejecting spliced/reordered chunks. |
| **`TM-OFF-03`** | **Corrupted & Truncated Containers** | Disk bit-rot, partial write, or active local tampering truncates `.zlof` or flips header/chunk/tag bytes. | Authenticated header tag + per-chunk 128-bit GCM tags + `total_chunks` / `plaintext_len` cross-check verified **before** releasing any plaintext; transitions item to `Failed (Corrupted)` and refuses playback. | Corruption/truncation fuzz & unit tests (`1-bit flip` in header, ciphertext, tag, chunk count, EOF truncation -> `0` plaintext bytes yielded). |
| **`TM-OFF-04`** | **Path Traversal & Symlink Escape** | Untrusted track/playlist metadata (`../../etc/passwd`, Windows `\\server\share`, NUL bytes) or pre-planted symlinks inside vault dir trick writer into overwriting arbitrary files. | Vault filenames are strictly hex/UUID (`[0-9a-f-]`) generated internally — **never** derived from track metadata. All vault/storage-dir ops verify canonical root confinement and reject symlinks (`symlink_metadata().file_type().is_symlink()`). | Adversarial path-traversal & symlink unit tests on Linux/Windows paths. |
| **`TM-OFF-05`** | **Cross-Account & Cross-Edition Leakage** | User switches accounts (Account A -> Account B) or runs Music S alongside Music Y and reads or decrypts another account/edition's cached tracks. | Vault paths, SQLite manifests, `VMK` keyring keys, HKDF `CEK` context, and `ZLOF` AAD all bind `(edition_id, provider_id, account_id)`. Account switch drops active `VMK` from RAM and switches manifest partition. | Account-switch negative test proving Account B cannot list or decrypt Account A's `.zlof` containers even if file is manually copied. |
| **`TM-OFF-06`** | **Token, Key & Signed-URL Leakage** | `VMK`, `CEK`, OAuth tokens, or signed media URLs leak into `tracing` logs, `logcat`, crash dumps, UI strings, or diagnostic bundles. | `SecretString` / `Zeroizing` wrappers printing `[REDACTED]`; structured logging filter redacts auth headers & query strings; diagnostic export excludes vault directory and scrubs sensitive keys. | Log-capture & diagnostic-bundle scan tests confirming `0` key/token/URL leaks. |
| **`TM-OFF-07`** | **Crash Recovery & Plaintext Residue** | Process killed (`SIGKILL`) or power lost mid-download or mid-playback leaves unencrypted audio in temp dirs or corrupts manifest state. | Zero plaintext temp files ever created; encrypted `.zlof.part` written atomically -> `fsync` -> `rename`; startup recovery unlinks orphan `.part` files and reconciles SQLite WAL journal cleanly. | Simulated `SIGKILL` / drop-mid-write tests asserting `0` plaintext files in temp/vault dirs and clean manifest recovery. |
| **`TM-OFF-08`** | **Unbounded Memory & Disk DoS** | Crafted manifest, 100k queue, or giant audio fixture causes OOM on `1 GiB` systems or fills the user's disk (`ENOSPC`). | Bounded `<= 64 KiB` chunk buffers, bounded async queue permits, `music-power` `UltraLow1GiB` clamping (`1` concurrent job), preflight + mid-write storage-budget & OS free-space checks, paged SQLite manifest (`<= 512` resident rows). | 100k manifest RSS test, disk-full (`ENOSPC`) / budget-exceeded tests, and large-file streaming peak-RSS test. |
| **`TM-OFF-09`** | **Archive, Transfer, Cloud-Sync & Backup Abuse** | Offline vault files get bundled into `transfer-*` exports, OS cloud sync (iCloud/OneDrive/Google Backup), Android MediaStore, or diagnostic ZIPs. | `transfer-*` crates have zero dependency on `music-offline` and explicitly reject vault paths; `.nomedia` + `allowBackup="false"` on Android; OS backup exclusion flags on macOS/iOS; diagnostic bundler skips `offline_vault/`. | Integration tests verifying Transfer exports & diagnostic bundles contain `0` vault files/audio blobs. |
| **`TM-OFF-10`** | **Licence Rollback, Clock Tampering & Stale Entitlement** | User rolls back system clock, restores old manifest backup, toggles Offline Mode, or replays stale token to play expired/revoked content. | Manifest tracks monotonic last-seen timestamp watermark (detecting backward clock jump -> transitions to `RefreshRequired` and denies playback); Offline Mode never skips `authorize_playback`; live providers use provider-specified clock/license rules. | Synthetic clock-rollback, expired-offline, revoked-online, and stale-manifest rollback tests. |
| **`TM-OFF-11`** | **Dependency Compromise & Supply Chain** | Malicious crate, unvetted crypto library, or license-incompatible dependency enters `music-offline`. | Strict `Cargo.lock` (`--locked` release builds), `deny.toml` (`wildcards = "deny"`, crates.io only, permissive license allowlist), `cargo audit`, updated CycloneDX 1.5 SBOM (`sbom/sbom.cdx.json`), secret scans. | CI `cargo deny`, `cargo audit`, SBOM validation, and secret-scan checks. |
| **`TM-OFF-12`** | **Interrupted Cancellation** | User cancels a download mid-stream; worker leaks file descriptors, continues writing, or leaves orphaned partial chunks eating storage budget. | Cooperative `CancellationToken` checked every `<= 64 KiB` chunk; drop guard closes handle, unlinks `.zlof.part`, releases concurrency permit, and reconciles storage budget atomically. | Rapid start/cancel race & concurrency tests asserting bounded cancellation latency and `0` leaked files/bytes. |
| **`TM-OFF-13`** | **Incomplete Logout / Revocation / Uninstall Cleanup** | User logs out, disconnects provider, revokes consent, or uninstalls app, yet encrypted vault files or keys linger (or conversely, unrelated local user music is accidentally deleted). | Logout/Disconnect/Revocation deletes scoped `VMK` from OS Keyring/Android Keystore, unlinks all scoped `.zlof`/`.part` files, and purges scoped SQLite manifest rows — while **strictly preserving** unrelated user-owned local audio files outside `offline_vault/`. | End-to-end disconnect/revocation test verifying vault + key deletion AND local user library preservation. |
| **`TM-OFF-14`** | **Disabled-Provider Network Egress** | Blocked or disabled commercial offline adapters emit silent preflight pings, license checks, or background refreshes at startup or idle. | Blocked adapters contain zero HTTP clients; offline coordinator initializes lazily (`0` startup network calls); Offline Mode suppresses optional network activity. | Network-egress test proving `0` outbound packets for disabled/blocked providers and in `edition-core`. |

---

## 5. Honest Documentation of Platform Security Limitations

ZeroLog commits to transparent, non-exaggerated security claims:

1. **Compromised Host OS / Rooted Device:** Application-level encryption (`ZLOF` v1 + OS Keyring / Android Keystore) cannot protect against malware executing under the same OS user account (Windows/Linux/macOS), kernel rootkits, privileged debuggers reading decrypted PCM frames from process memory, or rooted/unlocked Android devices with compromised TEE/Keystore.
2. **SSD / Flash Wear-Leveling & Forensic Deletion Limits:** Modern NVMe/SATA SSDs, eMMC/UFS smartphone storage, Copy-on-Write filesystems (`Btrfs`, `ZFS`, `APFS`), and OS volume snapshots relocate blocks asynchronously via firmware wear-leveling. Deleting files (`unlink`) or overwriting bytes from userspace **does not guarantee physical forensic erasure** of prior ciphertext blocks. Deleting the `VMK` from OS Keyring / Android Keystore provides practical cryptographic erasure against offline file recovery, while hardware-level forensic destruction remains an OS/full-disk-encryption responsibility outside ZeroLog's control.
3. **Unprivileged Local Clock Integrity:** When a device is completely offline without a hardware secure clock or provider-supplied TEE monotonic counter, userspace monotonic-watermark detection catches backward clock jumps relative to the last recorded run, but cannot defeat a user who rolls back the clock *and* restores a matching full filesystem snapshot simultaneously. Any future commercial provider integration MUST supply its own provider-approved DRM/trusted-time enforcement.
4. **External Provider Runtime Boundaries:** If an authorized future integration delegates offline playback to an official provider SDK or companion app (`ProviderManagedOffline`), the security of that provider's internal cache and DRM boundary rests with the provider's binary and OS sandboxing.
