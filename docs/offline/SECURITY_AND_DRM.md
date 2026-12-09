# ZeroLog Music — Offline Storage Security, Cryptography & DRM Boundary (`docs/offline/SECURITY_AND_DRM.md`)

**Date:** 2026-12-09  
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

All cryptographic primitives use vetted, reviewed RustCrypto / OS implementations already aligned with `deny.toml` (`aes-gcm` 0.10 with `zeroize`, `sha2` 0.10, `subtle` 2.6 constant-time comparisons, OS CSPRNG via `getrandom` 0.2, `zeroize` 1.8, and `rustix` `O_NOFOLLOW` on Unix) under `#![forbid(unsafe_code)]` in [`crates/music-offline/src/vault.rs`](../../crates/music-offline/src/vault.rs). **Zero custom ciphers, zero custom AEAD modes, and zero hand-rolled key schedules are permitted.**

### 1.1 Binary Container Specification (`ZLOF` v1 — Verbatim Match to `vault.rs`)

Each vaulted object is stored inside `<root_dir>/offline-vault/<edition>/<provider_scope_hash[0..32 hex]>/<account_scope_hash[0..32 hex]>/<object_id_hash[0..40 hex]>.zlof` (`VAULT_DIR_NAME = "offline-vault"`, `VAULT_FILE_EXT = "zlof"`) with zero user-supplied metadata in the filesystem path and a `.zerolog-no-export` (`VAULT_NO_EXPORT_MARKER`) sentinel in both the vault root and account partition directory.

```text
+==========================================================================================+
|                    ZLOF v1 Fixed Binary Header (`VAULT_HEADER_LEN = 124` bytes, LE)      |
+------------------------------------------------------------------------------------------+
| [0..4]     magic:               [u8; 4]  = b"ZLOF"                                       |
| [4..6]     version:             u16 (LE) = 1 (`VAULT_FORMAT_VERSION`)                    |
| [6..8]     flags:               u16 (LE) = 0 (reserved; any non-zero value rejected)     |
| [8..12]    chunk_size:          u32 (LE) = 1..=65_536 (`MAX_CHUNK_SIZE = 64 KiB`)        |
| [12..44]   provider_scope_hash: [u8; 32] = SHA-256("zlof:v1:provider:" || edition ||     |
|                                            ":" || provider)                              |
| [44..76]   account_scope_hash:  [u8; 32] = SHA-256("zlof:v1:account:" || edition ||      |
|                                            ":" || provider || ":" || account_id)         |
| [76..108]  object_id_hash:      [u8; 32] = SHA-256("zlof:v1:object:" || object_id)       |
| [108..116] total_plaintext_len: u64 (LE) = exact plaintext byte length                   |
| [116..124] total_chunks:        u64 (LE) = exact total chunk count (>= 1)                |
+==========================================================================================+
|              Encrypted Chunk Record Stream (chunk_index = 0 .. total_chunks - 1)         |
+------------------------------------------------------------------------------------------+
| For each chunk i in 0..total_chunks (25-byte LE record prefix + ciphertext||tag):         |
|   [0..8]   chunk_index: u64 (LE)         (strictly monotonic 0..total_chunks - 1)        |
|   [8..9]   is_final:    u8               (0 = non-final, 1 = final; others rejected)     |
|   [9..13]  ct_len:      u32 (LE)         (16..=chunk_size + 16; plaintext = ct_len - 16) |
|   [13..25] nonce:       [u8; 12]         (fresh 96-bit OS CSPRNG nonce via `getrandom`)  |
|   [25..25+ct_len] ciphertext_and_tag:    (AES-256-GCM ciphertext || 16-byte GCM tag)     |
+==========================================================================================+
```

- **Header Authentication & Constant-Time Scope Check:** On open, `VaultDecryptReader` checks `magic`, `version`, `flags == 0`, `chunk_size` bounds, and `total_chunks >= 1`, then verifies `(provider_scope_hash, account_scope_hash, object_id_hash)` in constant time (`subtle::ConstantTimeEq`) against the caller's `(KeyScope, object_id)`. Every header field is cryptographically authenticated via AES-256-GCM AAD on every chunk (and `total_chunks` + `total_plaintext_len` are bound into the final chunk's AAD). After the final chunk (`is_final == 1`), `VaultDecryptReader` confirms `plaintext_yielded == header.total_plaintext_len` and rejects any trailing unauthenticated bytes after EOF.

### 1.2 Key Management, Scope Binding & Nonce Uniqueness (`vault.rs` v1)

| Key / Value | Generation & Storage | Scope Binding & Cryptographic Protection | Lifecycle & Zeroization |
| --- | --- | --- | --- |
| **Scoped Vault Key (`VaultKey`, 256-bit AES-256-GCM)** | Generated directly from OS CSPRNG (`getrandom::getrandom`) into `Zeroizing<[u8; 32]>`. Stored exclusively in OS Keyring / Android Keystore under dedicated service `VAULT_KEYRING_SERVICE = "ch.zerolog.native-music-player.offline-vault"` with account label `"{edition}:{provider}:{hex(account_scope_hash)}"` — **strictly separate** from OAuth tokens (`ch.zerolog.native-music-player`). | One independent 256-bit AES-256-GCM key per `(edition, provider, account_id)` (`KeyScope`). v1 uses direct scoped AES-256-GCM keys (no separate HKDF sub-key derivation); cross-object and cross-account isolation are enforced cryptographically via per-scope keys + domain-separated SHA-256 scope/object hashes in every chunk's AAD. | Wrapped in `Zeroizing<[u8; 32]>` (`VaultKey` never implements `Serialize`; `Debug`/`Display` emit `"[REDACTED]"`). `aes-gcm` `zeroize` feature wipes round keys on drop. |
| **Per-Chunk Nonce (`[u8; 12]`, 96-bit)** | Fresh 96-bit OS CSPRNG nonce drawn via `getrandom::getrandom` for **every individual chunk** (`GCM_NONCE_LEN = 12`). | `StreamingVaultWriter` tracks `used_nonces: HashSet<[u8; 12]>` to enforce strict uniqueness within every write stream; any retry or redownload writes a new `.zlof.part.<uuid_v4>` with fresh random 96-bit nonces per chunk. | Stored in each chunk's 25-byte record prefix; bound with the chunk's AEAD tag and AAD. |
| **Per-Chunk Associated Authenticated Data (`build_chunk_aad`)** | **Non-final chunk (`121` bytes, LE):** `magic(4) \|\| version(2) \|\| flags(2) \|\| chunk_size(4) \|\| provider_scope_hash(32) \|\| account_scope_hash(32) \|\| object_id_hash(32) \|\| chunk_index(8) \|\| is_final(1) \|\| plaintext_len(4)`. **Final chunk (`137` bytes, LE):** appends `total_chunks(8) \|\| total_plaintext_len(8)`. | Cryptographically defeats header tampering, chunk reordering, chunk duplication/deletion, stream truncation, trailing garbage, splicing chunks across tracks, and moving `.zlof` containers across accounts or editions. | Verified **before** a single decrypted byte is exposed to the caller or Symphonia decoder. |

### 1.3 Streaming Decryption, Atomic `O_NOFOLLOW` Open & Zero Plaintext Temp Files
1. **Bounded Chunk Size (`<= 64 KiB`):** Both `StreamingVaultWriter` and `VaultDecryptReader` bound plaintext chunk size to `MAX_CHUNK_SIZE = 64 KiB` (`DEFAULT_CHUNK_SIZE = 64 KiB`), keeping active crypto memory O(1) well inside the `1 GiB` RAM budget.
2. **Verify-Before-Consume & Immediate Plaintext Zeroization:** Every chunk's 128-bit AES-256-GCM tag and AAD are verified prior to returning plaintext bytes to callers (`nmp-audio` / Symphonia streaming `ReadOnlySource`). In `VaultDecryptReader::load_next_chunk`, decrypted `plaintext` is wrapped in `Zeroizing::new(...)` immediately upon decrypt so **any** early return or length/trailing-byte failure wipes plaintext bytes on drop, and `self.buf` is zeroized on every chunk advance and drop.
3. **Zero Plaintext Temp Files & Atomic Staging:** Neither downloads nor playback ever write unencrypted audio to `/tmp`, `%TEMP%`, app cache, or removable media. `begin_write` creates `<object_hash>.zlof.part.<uuid_v4>` with `create_new(true)` (`O_CREAT | O_EXCL`) and Unix mode `0o600`, streams encrypted chunks directly, seeks back to write finalized `total_plaintext_len` and `total_chunks`, calls `sync_all()`, atomically `rename()`s to `<object_hash>.zlof`, and syncs the parent directory. Dropping or aborting `StreamingVaultWriter` before `finish()` immediately zeroizes `pending` and unlinks the `.part` file.
4. **Symlink & TOCTOU Hardening:** All vault directory and file operations enforce `reject_symlinks_under` (component-wise `symlink_metadata` + canonical containment). On Unix, `open_decrypt_reader` additionally opens `.zlof` containers atomically with `O_NOFOLLOW` (`rustix::fs::OFlags::NOFOLLOW`) so symlink substitution fails at `open(2)` with `OfflineError::SymlinkRejected` without a TOCTOU race. `is_vault_path` / `ensure_export_allowed` canonicalizes existing paths, symlink targets (including dangling symlinks), and deepest existing ancestors before checking `.zlof`, `offline-vault`, and `.zerolog-no-export` markers.
5. **No Secret or Credential Logging:** `VaultKey`, nonces, OAuth tokens, and any content URLs containing signed query parameters or credentials are wrapped in redacted types (`VaultKey` / `SecretString` / `Zeroizing`) and scrubbed by `crates/music-offline/src/redaction.rs` and diagnostic tests.

---

## 2. OS Keyring / Android Keystore Policy & Production Mock Rejection

| Platform | Authorized Vault Key Storage Backend | Access Control & Backup Policy | Behavior When Keystore Unavailable |
| --- | --- | --- | --- |
| **Windows 10/11 (`x64` / `ARM64`)** | Windows Credential Manager (`keyring` 3.6 `windows-native`), dedicated vault service `ch.zerolog.native-music-player.offline-vault`, account key `"{edition}:{provider}:{hex(account_scope_hash)}"`. | Per-user DPAPI-protected credential store; vault directory `<data_dir>\offline-vault` inherits strict per-user ACL and `.zerolog-no-export` marker. | **Fail closed:** Refuse persistent encrypted vault creation; never fall back to plaintext key files or insecure mock store. |
| **Linux (`x64` / `ARM64`)** | Freedesktop Secret Service (`libsecret`) / KWallet via `keyring` 3.6 (`sync-secret-service`), service `ch.zerolog.native-music-player.offline-vault`. | Vault directory `<data_dir>/offline-vault` created with mode **`0700`** and `.zerolog-no-export`; `.zlof` containers, manifest JSON files, and `.part`/`.tmp` files created with mode **`0600`**; `.zlof` reads enforce `O_NOFOLLOW`. | **Fail closed for persistent vault:** If no Secret Service daemon exists (e.g., minimal headless server), `VaultRuntimeMode::Production` refuses insecure/mock stores (`OfflineError::InsecureKeyStoreRejected`) rather than writing a plaintext key file. |
| **Android 16 (API 36, `arm64-v8a`)** | **Android Keystore** (`AES-256-GCM`, hardware-backed TEE/StrongBox where available, distinct alias `zerolog_music_offline_vmk_aes256` separate from OAuth alias `zerolog_music_token_aes256`) wrapping the per-scope `VaultKey` with AAD (`edition:provider:account`) into app-private `sec_offline_vmk_<hash>.enc`. | Stored strictly inside `Context.getFilesDir()/offline-vault` with `android:allowBackup="false"`, `.zerolog-no-export`, `.nomedia` sentinel (excluded from MediaStore indexing), and excluded from Android Auto Backup / cloud sync rules. | **Fail closed:** If Android Keystore encryption/decryption fails, return explicit error; **zero plaintext fallback**. |
| **macOS / iOS** *(Toolchain/hardware dependent — currently `HARDWARE NOT TESTED`)* | Apple Keychain (`apple-native`) with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (non-migrating, excluded from iCloud Keychain sync). | App-private `Application Support` `offline-vault` directory with `.zerolog-no-export` and `NSURLIsExcludedFromBackupKey = true` (excluded from Time Machine / iCloud backups). | **Fail closed:** Zero plaintext fallback. |

- **Production Mock Rejection:** `VaultKeyStore::security_level()` distinguishes `KeyStoreSecurityLevel::HardwareBackedOsKeyring` from `KeyStoreSecurityLevel::EphemeralTestMock`. `EncryptedVault::open_production` and `VaultRuntimeMode::Production` unconditionally reject `InMemoryTestKeyStore` with `OfflineError::InsecureKeyStoreRejected`.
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
| **`TM-OFF-02`** | **Key / Nonce Misuse** | Nonce reuse under the same AES-256-GCM key during retry, overwrite, or concurrent writes destroys confidentiality and authentication. | Per-scope 256-bit `VaultKey` + fresh 96-bit OS CSPRNG nonce (`getrandom`) for every chunk with per-stream uniqueness tracking (`used_nonces`); 121/137-byte chunk AAD binds `(magic, version, flags, chunk_size, provider_scope_hash, account_scope_hash, object_id_hash, chunk_index, is_final, plaintext_len)` and final `(total_chunks, total_plaintext_len)`. | Unit tests proving distinct nonces across chunks/retries and rejecting spliced, reordered, or duplicated chunks. |
| **`TM-OFF-03`** | **Corrupted & Truncated Containers** | Disk bit-rot, partial write, or active local tampering truncates `.zlof`, flips header/chunk/tag bytes, or appends trailing garbage. | Constant-time header scope check + per-chunk 128-bit AES-256-GCM tags + final-chunk AAD binding `total_chunks` / `total_plaintext_len` + strict post-final EOF check verified **before** releasing any plaintext; decrypted plaintext wrapped immediately in `Zeroizing::new(...)` so errors wipe memory on drop. | Corruption/truncation/trailing-byte unit tests (`1-bit flip` in header, ciphertext, tag, chunk count, EOF truncation -> `0` plaintext bytes yielded). |
| **`TM-OFF-04`** | **Path Traversal & Symlink Escape** | Untrusted track/playlist metadata (`../../etc/passwd`, Windows `\\server\share`, NUL bytes) or pre-planted symlinks inside vault dir trick writer/reader into accessing arbitrary files. | Vault paths use strictly SHA-256 hex prefixes (`<object_hash[0..40]>.zlof`) — **never** raw track metadata. All vault ops enforce `reject_symlinks_under` (component-wise `symlink_metadata` + canonical containment), Unix `open_decrypt_reader` uses atomic `O_NOFOLLOW`, and `is_vault_path` canonicalizes symlinks/ancestors before checking `.zlof`/`.zerolog-no-export`. | Adversarial path-traversal, `O_NOFOLLOW`, and symlink-indirection unit tests (`vault.rs`). |
| **`TM-OFF-05`** | **Cross-Account & Cross-Edition Leakage** | User switches accounts (Account A -> Account B) or runs Music S alongside Music Y and reads or decrypts another account/edition's cached tracks. | Vault paths, per-account manifests, `VaultKey` keyring labels, header scope hashes, and `ZLOF` v1 chunk AAD all bind `(edition, provider, account_id)`. Account switch/wipe drops and deletes scoped keys. | Account-switch negative test proving Account B cannot list or decrypt Account A's `.zlof` containers even if file is manually copied. |
| **`TM-OFF-06`** | **Token, Key & Signed-URL Leakage** | `VaultKey`, OAuth tokens, or signed media URLs leak into `tracing` logs, `logcat`, crash dumps, UI strings, or diagnostic bundles. | `VaultKey` / `SecretString` / `Zeroizing` wrappers printing `[REDACTED]`; `redaction.rs` scrubs auth headers, query strings, paths, and raw keys; manifest `validate_no_secrets()` rejects embedded credentials or 64-hex key strings. | Log-capture & diagnostic-bundle scan tests confirming `0` key/token/URL leaks. |
| **`TM-OFF-07`** | **Crash Recovery & Plaintext Residue** | Process killed (`SIGKILL`) or power lost mid-download or mid-playback leaves unencrypted audio in temp dirs or corrupts manifest state. | Zero plaintext temp files ever created; encrypted `.zlof.part.<uuid>` written atomically (`0o600`, `create_new`) -> `sync_all()` -> `rename()` + parent dir sync; `recover_interrupted_writes` unlinks orphan `.part`/`.tmp` files and reconciles SHA-256-verified manifests cleanly. | Simulated `SIGKILL` / drop-mid-write tests asserting `0` plaintext files in temp/vault dirs and clean manifest recovery. |
| **`TM-OFF-08`** | **Unbounded Memory & Disk DoS** | Crafted manifest, 100k queue, or giant audio fixture causes OOM on `1 GiB` systems or fills the user's disk (`ENOSPC`). | Bounded `<= 64 KiB` chunk buffers, bounded async queue permits, `music-power` `UltraLow1GiB` clamping (`1` concurrent job), preflight + mid-write storage-budget & OS free-space checks, compact `Box<str>` manifest entries with O(1) counters & `list_page` pagination. | 100k manifest RSS test (`<= 60 MiB`), disk-full (`ENOSPC`) / budget-exceeded tests, and large-file streaming peak-RSS test. |
| **`TM-OFF-09`** | **Archive, Transfer, Cloud-Sync & Backup Abuse** | Offline vault files get bundled into `transfer-*` exports, OS cloud sync (iCloud/OneDrive/Google Backup), Android MediaStore, or diagnostic ZIPs. | `.zerolog-no-export` markers + canonicalized `is_vault_path` / `ensure_export_allowed` guard enforced by Transfer Workbench on export, import, drag-and-drop, and quick-browse; `.nomedia` + `allowBackup="false"` on Android; OS backup exclusion flags on macOS/iOS; diagnostic bundler skips `offline-vault/`. | Integration & symlink-indirection tests verifying Transfer exports & diagnostic bundles contain `0` vault files/audio blobs. |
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
