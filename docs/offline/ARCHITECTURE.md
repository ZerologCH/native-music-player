# ZeroLog Music — Offline Playback & Conditional Downloads Architecture (`docs/offline/ARCHITECTURE.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Operator / Owner:** Gian-Luca Luongo (ZeroLog — natural person, Dorfstrasse 77, 5430 Wettingen, Switzerland; `info@zerolog.ch`; not entered in the commercial register)  
**License:** 100% MIT (`LICENSE`) for ZeroLog-authored code *(proprietary provider SDKs, DRM libraries, and protected media are NOT relicensed under MIT)*  
**Related Documents:** [`PROVIDER_CAPABILITIES.md`](PROVIDER_CAPABILITIES.md) · [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md) · [`COUNCIL.md`](COUNCIL.md) · [`BENCHMARKS.md`](BENCHMARKS.md) · [`TEST_REPORT.md`](TEST_REPORT.md) · [`USER_GUIDE.md`](USER_GUIDE.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`docs/transfer/ARCHITECTURE.md`](../transfer/ARCHITECTURE.md) · [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)

> ### Architectural & Governance Notice (Zero Unauthorized Provider Downloads)
> This specification defines the provider-independent Rust offline architecture, encrypted local/synthetic storage vault, bounded download scheduler, 13-state entitlement lifecycle, and edition-isolation boundaries required for **ZeroLog Music Core**, **ZeroLog Music S**, and **ZeroLog Music Y**.
> - **No unauthorized provider downloads:** ZeroLog Music MUST NOT obtain, cache, decrypt, extract, transcode, export, copy from official clients, or play protected Spotify or YouTube Music media offline until an explicit written provider authorization, approved interface/SDK, and exact scope are recorded in [`policy/approval-registry.json`](../../policy/approval-registry.json) (Gates **`O5-S`**, **`O5-Y`**, **`G4`**).
> - **Release hold unchanged:** Completing offline architecture or local/synthetic fixtures (`O1`–`O4`) does not alter the existing release-hold decision (`G8` / `O7`) and is not proof of provider approval.
> - **Unrelaxed mission targets:** The existing `1 GiB` total-system-RAM floor (`<= 30 MiB` idle, `<= 60 MiB` 100k loaded, `<= 100 MiB` playback, `<= 0.1%` idle CPU), `>= 1,000 FPS` sustained reference iGPU rendering, and `20×` minimum / `50×` target comparative speedup on permitted workloads remain strictly intact.

---

## 1. Architectural Thesis & Non-Negotiable Constraints

The offline playback subsystem extends ZeroLog Music additively without restarting or regressing completed security, performance, transfer, accessibility, or SDK work:

1. **Pure-Rust Native Core (`crates/music-offline`):** Zero Electron shell and zero auxiliary browser runtime solely for offline storage. Any future provider-mandated playback/DRM component may be introduced **only** through an explicitly authorized integration and must be accounted for separately and in aggregate in RAM/CPU/energy budgets.
2. **Strict Separation of Concerns:** Capability policy, bounded async scheduling, 13-state entitlement lifecycle, encrypted local storage (`ZLOF` v1), and event-driven UI projection live in provider-independent modules decoupled from any commercial provider adapter.
3. **Genuine Product & Edition Isolation:** **ZeroLog Music Core**, **ZeroLog Music S**, and **ZeroLog Music Y** remain distinct products with compile-time `compile_error!` guards, separate app identities, separate vault directories, separate OS keyring namespaces, and zero cross-provider playback or shared provider-content vaults.
4. **Fail-Closed Capability Governance:** Every commercial provider route defaults to `ApprovalRequired`, `Unsupported`, or `Revoked`. No development flag, configuration file toggle, environment variable, or user-supplied API key can activate an unauthorized commercial offline route.
5. **Lazy Initialization & `0 Hz` Idle Discipline:** Offline subsystems instantiate lazily (`Option<Box<OfflineCoordinatorState>> = None` at startup), introducing no unmeasured startup regression, zero background polling threads, zero unsolicited network calls, and zero idle UI invalidations.
6. **Zero Telemetry & Zero Artificial ZeroLog Limits:** ZeroLog operates no cloud storage, no central key escrow, no telemetry beacons, and no artificial download-count paywalls — while strictly enforcing provider-mandated device, storage, subscription, territorial, content, and reporting rules where an authorized route exists.
7. **Preserved Authentication UX:** Existing one-click OAuth 2.0 PKCE (`S256`) system-browser / Chrome Custom Tabs entry points remain unchanged; session cookie capture (`SAPISID`/`sp_dc`), User-Agent spoofing, hidden playback, and undocumented endpoints remain permanently prohibited.

---

## 2. Workspace Crate Topology (`crates/music-offline`)

`crates/music-offline` is added to the workspace alongside `crates/music-power`, `crates/music-sdk`, and `crates/transfer-*`, reusing existing abstractions (`nmp-core`, `nmp-auth`, `music-power`, `nmp-storage`) rather than duplicating them.

```text
+============================================================================================+
|                      NATIVE DOWNLOADS UI (Swiss Console Concept A)                         |
|           apps/desktop (egui/wgpu)  ·  apps/mobile (Android 16 / egui)                     |
|   Lazy Option<Box<OfflineUiState>> — 0 B heap & 0 Hz idle repaints until user opens view   |
+=============================================+==============================================+
                                              | Event-driven coalesced snapshots (<= 10 Hz)
                                              v
+============================================================================================+
|                       crates/music-offline (Provider-Independent Core)                     |
|                                                                                            |
|  +--------------------------------------------------------------------------------------+  |
|  | OfflineCoordinator (bounded async job engine, tokio bounded mpsc/semaphore)          |  |
|  |  • Queueing, pause/resume, cancel, retry-with-backoff, Retry-After respect           |  |
|  |  • Storage budget guard (preflight + mid-write free-space checks, ENOSPC handling)   |  |
|  |  • music-power integration (Automatic / Balanced / Eco / Extreme, 1 GiB clamping)    |  |
|  +------------------+-----------------------------------------------+-------------------+  |
|                     |                                               |                      |
|                     v                                               v                      |
|  +-------------------------------------------+  +---------------------------------------+  |
|  | Capability & 13-State Entitlement Policy  |  | OfflineProvider Trait (Contract Only) |  |
|  |  • OfflineCapability (6 explicit states)  |  |  • Local / Synthetic Fixture Adapter  |  |
|  |  • OfflineItemState (13 explicit states)  |  |    [implemented for O1–O4 testing]    |  |
|  |  • Fail-closed ApprovalRegistry verifier  |  |  • Spotify Approved SDK Adapter       |  |
|  |  • Separated SyntheticEntitlementAuthority|  |    [ABSENT / BLOCKED until O5-S]      |  |
|  |    (feature-gated; rejects live IDs)      |  |  • YouTube Approved Partner Adapter   |  |
|  +------------------+------------------------+  |    [ABSENT / BLOCKED until O5-Y]      |  |
|                     |                           +-------------------+-------------------+  |
|                     v                                               |                      |
|  +------------------------------------------------------------------+-------------------+  |
|  | Vault, Manifest & Transactional Journal (Edition + Provider + Account Scoped)        |  |
|  |  • ZLOF v1 streaming AES-256-GCM container (<= 64 KiB chunks, local/synthetic ONLY)  |  |
|  |  • SQLite manifest (columnar paged for 100k entries) + atomic recovery journal       |  |
|  |  • Provider-managed store delegation hook (ZeroLog MUST NOT intercept DRM bytes)     |  |
|  +------------------+-----------------------------------------------+-------------------+  |
+=====================|===============================================|======================+
                      |                                               |
                      v                                               v
+--------------------------------------------+  +--------------------------------------------+
| Existing OS Credential Store / DRM Boundary|  | Existing Playback Pipeline (Authorised)    |
|  • nmp-auth::OsKeyringTokenStore (Desktop) |  |  • nmp-audio (Symphonia 73 KiB streaming   |
|  • Android Keystore AES-256-GCM (Mobile)   |  |    decode over verified ZLOF chunks ONLY   |
|  • Provider-mandated DRM boundary (future) |  |    for local/synthetic fixtures)           |
|  • Production rejects insecure mock stores |  |  • Provider-approved playback SDK (future) |
+--------------------------------------------+  +--------------------------------------------+
```

### 2.1 Internal Module Layout (`crates/music-offline/src/`)

| Module | Responsibility | Forbidden Dependencies / Invariants |
| --- | --- | --- |
| `capability.rs` | Defines `OfflineCapability`, `ProviderOfflineDescriptor`, and fail-closed policy evaluation against documentary approval evidence. | Never reads env vars, CLI debug flags, or user-supplied keys to unlock commercial providers. |
| `state.rs` | Implements the explicit 13-state `OfflineItemState` finite state machine and validated transition table. | Rejects illegal transitions (e.g., `Queued -> Playable` skipping `Verified` and entitlement check). |
| `entitlement.rs` | `EntitlementEvaluator` trait, playback authorization checks, clock-skew policy hooks, and feature-gated `SyntheticEntitlementAuthority`. | Zero hardcoded universal expiry (no assumed 30-day rule for live providers); synthetic authority hard-rejects live `ProviderId::Spotify` / `ProviderId::YouTubeMusic`. |
| `provider.rs` | Provider-independent `OfflineProvider` async trait, bounded transfer stream abstraction, and `BlockedOfflineProvider` fail-closed stub. | Contains zero hardcoded provider download URLs, proprietary DRM formats, or license server protocols. |
| `coordinator.rs` | `OfflineCoordinator` owning bounded async job channels, concurrency permits, deduplication of active job IDs, pause/resume/cancel, and coalesced UI snapshot emission. | Lazy-constructed; spawns zero threads when uninitialized or idle (`0 Hz`). |
| `scheduler.rs` | Concurrency/bandwidth/network/battery policy derived from `music-power::ResourceBudget`, exponential backoff + jitter, `Retry-After` respect, bounded timeouts. | Never rotates accounts, credentials, client IDs, or endpoints to increase throughput. |
| `vault.rs` | `ZLOF` v1 streaming AES-256-GCM chunk writer/reader (`<= 64 KiB` chunks), HKDF per-object key derivation, unique 96-bit nonces, AAD verification, zero plaintext temp files. | Local/synthetic fixtures only unless explicitly permitted as supplementary protection by a written provider spec. |
| `manifest.rs` | Account/edition-scoped SQLite manifest (`offline_items`, `offline_collections`, `offline_storage_budget`), keyset-paged queries for 100k items, and atomic write-ahead recovery journal. | Strictly excluded from `transfer-*`, cloud sync, backups, and diagnostic exports. |
| `keystore.rs` | Vault Master Key (`VMK`) binding to `nmp-auth` OS Keyring / Android Keystore with strict namespace separation from OAuth tokens and production rejection of mock keystores. | Zero plaintext key files on disk; zero key escrow; `Zeroizing<[u8; 32]>` memory hygiene. |
| `synthetic.rs` | Feature-gated (`offline-synthetic-demo` / `cfg(test)`) deterministic audio fixture generator (PCM/FLAC/OGG sine/chirp streams) and simulated download/licence provider. | Cannot compile into production provider routes; always visibly labeled `Synthetic Demo`. |
| `metrics.rs` | In-process local counters for benchmark harness (encryption throughput, chunk verify latency, first playable frame, peak buffer bytes, cancellation latency). | Zero network egress; zero telemetry upload. |

---

## 3. Edition Isolation & Compile-Time `compile_error!` Guards

ZeroLog Music maintains four auditable build profiles (`apps/desktop/Cargo.toml` and `apps/desktop/src/main.rs`). Offline support extends these exact editions **without breaking or loosening any existing mutual-exclusion guard**:

| Edition Profile | Cargo Features | Compiled Streaming Providers | Compiled Offline Adapters | Vault Root Namespace | Keyring / App Scope |
| --- | --- | --- | --- | --- | --- |
| **1. ZeroLog Music Core** | `--no-default-features --features edition-core` *(+ optional `offline-local`)* | Local, Radio, Self-Hosted, Bandcamp handoff *(ZERO Spotify, ZERO YouTube, ZERO loopback bridge)* | Local/Owner-Authorised vault (`LocalOnly`) + optional `offline-synthetic-demo` in test/demo builds ONLY | `.../ZeroLogMusicCore/offline_vault/core/` | `ch.zerolog.music.core` (`offline-vault:core:...`) |
| **2. YouTube Music Proposal (`ZeroLog Music Y`)** | `--no-default-features --features edition-youtube-proposal` | Local + YouTube Data API v3 + visible IFrame ONLY *(ZERO Spotify)* | Local vault + `YouTubeOfflineStub` (`ApprovalRequired` — fail-closed; ZERO Spotify offline code) | `.../ZeroLogMusicY/offline_vault/youtube-proposal/` | `ch.zerolog.music.y` (`offline-vault:youtube:...`) |
| **3. Spotify Proposal (`ZeroLog Music S`)** | `--no-default-features --features edition-spotify-proposal` | Local + Spotify Web API v1 / Connect ONLY *(ZERO YouTube / IFrame)* | Local vault + `SpotifyOfflineStub` (`ApprovalRequired` — fail-closed; ZERO YouTube offline code) | `.../ZeroLogMusicS/offline_vault/spotify-proposal/` | `ch.zerolog.music.s` (`offline-vault:spotify:...`) |
| **4. Multi-Provider `[Gated]`** | `edition-multi-gated` *(workspace default)* | Local + Radio + gated commercial UI *(Spotify live disabled unless `spotify-approved-combined`)* | Local vault + fail-closed `ApprovalRequired` stubs for Spotify & YouTube | `.../NativeMusicPlayer/offline_vault/multi-gated/` | `ch.zerolog.native-music-player` (`offline-vault:multi:...`) |

### 3.1 Mandatory Compile-Time Guards (Wave 5A Implementation Contract)

In addition to the existing `compile_error!` guards in `apps/desktop/src/main.rs:20-75`, `crates/music-offline` and edition entry points MUST enforce:

1. **Core Zero-Provider-SDK Guard:** `edition-core` MUST fail to compile (`compile_error!`) if any commercial offline adapter feature (`offline-spotify-approved`, `offline-youtube-approved`, `provider-spotify-*`, `provider-youtube`) is enabled.
2. **Music S vs. Music Y Offline Mutual Exclusion:**
   - `edition-spotify-proposal` MUST fail to compile if any YouTube playback or offline adapter feature is enabled.
   - `edition-youtube-proposal` MUST fail to compile if any Spotify playback or offline adapter feature is enabled.
3. **Production vs. Synthetic Demo Guard:** `offline-synthetic-demo` MUST be isolated from live commercial provider traits and MUST fail compile-time or policy-construction checks if paired with any future `offline-spotify-approved` or `offline-youtube-approved` release feature.
4. **No Mock Keystore in Production:** `music-offline`'s in-memory/file test keystore MUST be gated strictly behind `#[cfg(any(test, feature = "test-insecure-keystore"))]` and emit a `compile_error!` if combined with release production features (`not(debug_assertions)` without explicit test harness flag), ensuring production builds reject mock credential stores at both compile time and runtime.
5. **Binary & Runtime Verification (Gate `O3`):** Every edition binary is audited via `cargo tree -e features`, `strings -a` (proving `0` forbidden cross-provider symbols/URLs), runtime egress policy tests (`0` network calls for disabled/blocked providers), installer identity checks, and account-scoped vault path tests.

---

## 4. Capability Taxonomy & Fail-Closed Policy

Every provider and content origin resolves to exactly one explicit `OfflineCapability` variant evaluated before any UI action, queue request, storage write, or playback handoff:

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfflineCapability {
    /// User-owned local media or owner-authorized synthetic fixtures.
    /// Zero commercial provider dependency; playable without any cloud account.
    LocalOnly,
    /// Offline caching, DRM, and playback are delegated exclusively to an official
    /// provider application/SDK installed on the device (e.g., Spotify Mobile App Remote SDK
    /// where supported and authorized). ZeroLog does NOT store protected audio bytes.
    ProviderManagedOffline,
    /// Explicit written partner/provider authorization covering product, OS, SDK/version,
    /// delivery, DRM, license lifecycle, reporting, and revocation is recorded and active.
    PartnerOfflineApproved,
    /// Provider terms restrict or condition offline playback and no written approval
    /// covers this edition/platform. UI stays non-actionable; coordinator rejects jobs.
    ApprovalRequired,
    /// Platform, content type (e.g., live Internet Radio stream, Bandcamp ExternalLink),
    /// or provider does not support offline playback.
    Unsupported,
    /// Previously authorized route or user entitlement has been revoked or terminated;
    /// immediate playback denial and provider-mandated cleanup are required.
    Revoked,
}
```

### 4.1 Fail-Closed Evaluation Rules

1. **Ambiguity Fails Closed:** Any missing approval registry record, expired approval date, edition mismatch, OS mismatch, SDK version mismatch, corrupted registry JSON, or unknown provider ID resolves to `OfflineCapability::ApprovalRequired` (or `Revoked` if previously active and invalidated) and **denies queueing, downloading, and offline playback**.
2. **Zero Informal Overrides:** Environment variables (e.g., `ZEROLOG_ENABLE_OFFLINE=1`), config JSON edits, debug builds, CLI switches, or user-supplied OAuth client IDs/API keys **MUST NEVER** upgrade `ApprovalRequired`, `Unsupported`, or `Revoked` to `PartnerOfflineApproved` or `ProviderManagedOffline`.
3. **Registry Evidence Requirement:** Moving any live commercial provider out of `ApprovalRequired` requires an audited entry in `policy/approval-registry.json` containing documentary evidence, exact scope (`product`, `os`, `sdk_version`, `territory`, `granted_rights`, `license_lifecycle`, `storage_mandate`, `reporting_requirements`, `revocation_terms`), and explicit Owner (`Gian-Luca Luongo`) review of written provider terms — **never** automated enablement from an email reply.

---

## 5. `OfflineProvider` Trait Contract

The provider-independent `OfflineProvider` trait expresses orchestration intent without dictating provider-proprietary endpoints, DRM formats, or storage mechanisms:

```rust
#[async_trait]
pub trait OfflineProvider: Send + Sync {
    /// Stable provider identifier (`nmp_core::ProviderId` or `LocalFixture`).
    fn provider_id(&self) -> OfflineOriginId;

    /// Evaluates current offline capability for `(edition, platform, account)`.
    fn capability(&self, ctx: &PolicyContext) -> CapabilityResolution;

    /// Discovers whether a specific track, album, or playlist is eligible to be queued.
    async fn inspect_eligibility(
        &self,
        account: &AccountScope,
        target: &OfflineTargetRef,
    ) -> Result<EligibilityDecision, OfflineError>;

    /// Acquires an authorized transfer handle or delegates download to a provider-managed store.
    /// For `ApprovalRequired` / `Unsupported` / `Revoked`, unconditionally returns `Err(OfflineError::NotAuthorized)`.
    async fn begin_transfer(
        &self,
        account: &AccountScope,
        request: &DownloadRequest,
        cancel: CancellationToken,
    ) -> Result<TransferAcquisition, OfflineError>;

    /// Refreshes entitlement / offline license status when online and permitted.
    async fn refresh_entitlement(
        &self,
        account: &AccountScope,
        item_ids: &[OfflineItemId],
    ) -> Result<Vec<EntitlementUpdate>, OfflineError>;

    /// Authorizes offline playback right before play begins (never skipped in Offline Mode).
    /// Returns either a verified local/synthetic decrypting reader handle OR an opaque
    /// provider-managed playback directive — never raw decrypted provider audio.
    async fn authorize_playback(
        &self,
        account: &AccountScope,
        item_id: &OfflineItemId,
        clock: &dyn ClockSource,
    ) -> Result<PlaybackAuthorization, OfflineError>;

    /// Inspects storage usage (ZeroLog vault bytes for local/synthetic, or reported
    /// provider-managed cache size where the provider SDK exposes it).
    async fn storage_summary(&self, account: &AccountScope) -> Result<StorageUsage, OfflineError>;

    /// Removes one item or wipes all account-scoped offline assets (logout/revocation/user action).
    async fn remove_items(
        &self,
        account: &AccountScope,
        scope: RemovalScope,
    ) -> Result<RemovalReport, OfflineError>;
}
```

### 5.1 Provider-Managed Store vs. ZeroLog Encrypted Vault

- **`LocalOnly` (Owner-Authorized Local / Synthetic Fixtures):** Uses ZeroLog's `ZLOF` v1 streaming AES-256-GCM vault (`vault.rs`), scoped per `(edition, origin, account)` and verified chunk-by-chunk into `nmp-audio`'s `73 KiB` streaming Symphonia pipeline.
- **`ProviderManagedOffline` (e.g., potential future Spotify Mobile App Remote SDK):** ZeroLog **does not** download audio streams or store protected bytes in `ZLOF`. ZeroLog delegates playback and caching state queries strictly through the official provider SDK boundary and never copies files from official provider client directories.
- **`PartnerOfflineApproved` (future written partner specification):** Uses **only** the provider-mandated delivery interface, DRM container, device binding, and playback boundary. ZeroLog's `ZLOF` vault must **not** intercept, unwrap, or re-encrypt protected provider bytes unless explicitly specified and approved in writing by the provider.

---

## 6. Explicit 13-State Entitlement & Offline Lifecycle State Machine

A completed transfer (`Verified`) is **never** equivalent to permission to play (`Playable`). Every tracked offline item persists an explicit state in the transactional manifest journal across exactly **13 canonical states**:

```text
  [NotSupported]          [ApprovalRequired]
   (terminal for           (fail-closed gate;
    unsupported             no download/play)
    items/providers)

         +------------------------------------------------------------------+
         | (revoked online / rights withdrawn / account disconnect)         |
         v                                                                  |
    [Revoked] ----------------------------------------------------> [Removed]
         ^                                                              ^
         | (rights withdrawn)                                           | (user remove /
         |                                                              |  logout / wipe)
    [Eligible] ---> [Queued] ---> [Downloading] ---> [Verified] ---> [Playable]
         ^             |  ^          |    |              |              |   ^
         |             |  |          v    |              | (entitlement |   | (renew OK)
         |             |  +---- [Paused]  |              |  denied /    v   |
         |             |          |       | (I/O, net,   |  corrupt) [RefreshRequired]
         |             |          |       |  budget,     |              |
         |             |          |       v  integrity)  |              | (grace lapsed /
         |             |          +---> [Failed] <-------+              v  offline expiry)
         |             |                   |                        [Expired]
         |             +-------------------+ (retry / redownload)       |
         +--------------------------------------------------------------+
                  (re-eligible after renewal / user retry)
```

### 6.1 Canonical 13-State Semantics & Transition Invariants

| # | State | Playable Offline? | Meaning & Entry Condition | Allowed Outgoing Transitions |
| ---: | --- | :---: | --- | --- |
| 1 | **`NotSupported`** | No | Provider, platform, or media kind (e.g., live radio stream) does not support offline playback. | *(None — static capability boundary)* |
| 2 | **`ApprovalRequired`** | No | Commercial provider lacks written offline authorization for this edition/platform (default for Spotify & YouTube Music). | *(None at runtime — requires signed build + verified registry approval `O5-S`/`O5-Y`)* |
| 3 | **`Eligible`** | No | Item passed capability & initial eligibility checks (`LocalOnly`, synthetic demo, or future approved route) and can be queued by the user. | `-> Queued`, `-> Revoked`, `-> NotSupported` |
| 4 | **`Queued`** | No | User-initiated job accepted into bounded FIFO/priority queue after preflight storage-budget check. | `-> Downloading`, `-> Paused`, `-> Failed`, `-> Removed` |
| 5 | **`Downloading`** | No | Active bounded chunk transfer/ingestion writing atomically to staging container (zero plaintext temp files). | `-> Verified`, `-> Paused`, `-> Failed`, `-> Revoked`, `-> Removed` |
| 6 | **`Paused`** | No | Transfer suspended by user, `music-power` Eco/battery policy, metered-network rule, memory pressure, or `Retry-After` backoff. | `-> Queued`, `-> Downloading`, `-> Failed`, `-> Removed` |
| 7 | **`Verified`** | **No** *(Gate Required)* | Container written atomically and full cryptographic header/chunk integrity verified, **awaiting explicit entitlement/licence authorization check**. | `-> Playable`, `-> RefreshRequired`, `-> Expired`, `-> Revoked`, `-> Failed`, `-> Removed` |
| 8 | **`Playable`** | **Yes** *(Re-checked at Play)* | Both integrity (`Verified`) AND active valid entitlement/licence confirmed at playback initiation. | `-> RefreshRequired`, `-> Expired`, `-> Revoked`, `-> Failed` *(corruption detected)*, `-> Removed` |
| 9 | **`RefreshRequired`** | No *(Unless Provider Spec Grants Grace)* | Online entitlement/licence check needed before next play (approaching expiry, token renewal needed, or clock anomaly detected). | `-> Playable` *(after valid online renewal)*, `-> Expired`, `-> Revoked`, `-> Failed`, `-> Removed` |
| 10 | **`Expired`** | No | Offline entitlement window lapsed while offline or renewal failed past deadline. Playback hard-denied until valid online renewal or removal. | `-> RefreshRequired`, `-> Playable` *(after valid online renewal)*, `-> Revoked`, `-> Removed` |
| 11 | **`Revoked`** | No | Provider revoked rights, user lost subscription tier, account disconnected/logged out, or approval registry invalidated. Triggers mandatory cleanup/key purge. | `-> Removed` |
| 12 | **`Failed`** | No | Recoverable error (`ENOSPC`, permission denied, network timeout, interrupted write, corrupted chunk/AAD failure, HTTP `429`/`5xx`). Playback refused; user offered authorized retry/redownload or removal. | `-> Queued` *(user retry)*, `-> Removed` |
| 13 | **`Removed`** | No | Vault container unlinked, per-object keys/metadata purged from manifest, storage budget reclaimed. | `-> Eligible` *(if item still exists in library)* |

### 6.2 Live Provider vs. Synthetic Entitlement Rules

- **Live Providers (Future Post-`O5` Only):** Expiry intervals, offline grace windows, device counts, clock-trust validation, geographic/territorial conditions, subscription tier checks, rights withdrawal cleanup, and mandatory offline playback reporting MUST come verbatim from the approved provider specification. ZeroLog MUST NOT hardcode an assumed universal 30-day expiry, MUST NOT treat a cached `"Premium"` UI label as sole playback authority, and MUST NOT allow clock rollback, stale tokens, account switching, Offline Mode toggles, or retry loops to bypass checks. When no approved specification exists, playback is denied and the blocker is reported.
- **Mandatory Provider Reporting vs. Zero ZeroLog Telemetry:** ZeroLog collects zero telemetry of its own, but MUST NOT block, suppress, fabricate, or manipulate mandatory provider playback accounting or ad-integrity signals required by an authorized provider specification. If a provider requirement conflicts irreconcilably with product constraints, ZeroLog holds and documents the route rather than circumventing it.
- **Separated Synthetic Entitlement Authority (`offline-synthetic-demo` / tests only):** Implements a deterministic injectable `TestClock` and signed local test licences to exercise initial eligibility, renewal, offline expiry, online revocation, account deletion, rights withdrawal, corrupted metadata, interrupted renewal, rollback detection, and denied access. It explicitly rejects `ProviderId::Spotify`, `ProviderId::YouTubeMusic`, and all commercial IDs at type/runtime boundaries and is unreachable from production provider routes.

---

## 7. `OfflineCoordinator`, Bounded Scheduler & Disk Management

### 7.1 Bounded Memory & Async Queueing
- **Zero Full-File Buffering:** Audio payloads are streamed strictly in bounded chunks (`<= 64 KiB` per chunk, matching `nmp-audio`'s `73 KiB` streaming decode scratch discipline) so 100 MiB+ lossless FLAC fixtures never spike RSS.
- **Bounded Channel & Queue Depth:** Command and progress channels use fixed-capacity `tokio::sync::mpsc::channel` queues; UI reads coalesced progress snapshots (`<= 10 Hz` ceiling while actively downloading, collapsing immediately to `0 Hz` `RepaintDecision::Wait` when paused, idle, or minimized).
- **Duplicate Job Guard:** Submitting an already `Queued`, `Downloading`, or `Playable` `(account, origin, item_id)` deduplicates idempotently instead of spawning duplicate work.

### 7.2 `music-power` Integration & Concurrency Policy

`OfflineScheduler` reads `music_power::ResourceBudget`, `PerformanceProfile`, `PowerSource`, `LowMemoryTier`, and `MemoryPressureLevel` directly:

| System / Power Condition | Effective Concurrency | Chunk Buffer Pool Cap | Network & Auto-Refresh Policy |
| --- | :---: | :---: | --- |
| **`UltraLow1GiB` (`<= 1,024 MiB` RAM) or `Eco` Profile** | **`1`** active job | **`256 KiB`** (`4 × 64 KiB`) | Strict pause on `MemoryPressureLevel::Critical`; conservative disk fsync batching |
| **Battery Power (`PowerSource::Battery`) — `Balanced` / `Automatic`** | **`1`** active job *(paused if battery `<= 20%` and Battery Restriction enabled)* | **`512 KiB`** | Respects mobile Wi-Fi-only toggle; defers optional auto-refresh |
| **AC Power (`PowerSource::Ac`) — `Balanced` / `Automatic` (`>= 4 GiB` RAM)** | **`2`** active jobs | **`1 MiB`** | Respects provider `Retry-After` and quota caps |
| **AC Power — `ExtremePerformance` (`>= 4 GiB` RAM)** | **`2`–`3`** local/fixture jobs *(provider concurrency cap ALWAYS wins)* | **`2 MiB`** | Provider rate/concurrency limits strictly override local preference |

- **Backoff, Retries & Resume:** Exponential backoff with deterministic bounded jitter; honors HTTP `Retry-After` headers verbatim; bounded connect/read timeouts; **zero** credential, account, client-ID, or endpoint rotation; resume only when explicitly supported and authorized by the source, otherwise clean atomic restart.

### 7.3 Disk Management, Budgets & Transactional Recovery
- **User-Configurable Storage Budget:** Users set their own storage cap (e.g., `512 MiB` – unconstrained local disk headroom, with zero monetized tier caps).
- **Free-Space & Failure Handling:** Checks available filesystem free space and remaining user budget **before** queueing and **during** chunk writes; cleanly handles `ENOSPC` (disk full), interrupted writes, `SIGKILL` crashes, removable-storage disconnects, and OS permission errors without corrupting the manifest.
- **Transactional Journal & Crash Recovery:** Every state transition writes through SQLite WAL transactions + atomic manifest/staging rename (`<uuid>.zlof.part` -> `sync_all()` -> atomic `rename` to `<uuid>.zlof`). On startup (lazily on first offline open or recovery check), any orphan `.part` staging files are immediately unlinked and interrupted `Downloading` jobs transition safely to `Paused` or `Failed` (never `Verified` or `Playable`).
- **Corruption Detection:** If header MAC or any chunk AEAD authentication tag fails during verification or playback, playback stops immediately, item state transitions to `Failed (Corrupted)`, and the user is offered authorized redownload or removal.
- **No Cross-Account / Cross-Provider Deduplication of Protected Objects:** Provider objects are strictly isolated per `(edition, provider, account)`. No offline audio is ever placed on ZeroLog infrastructure or external NAS shares automatically. Local user-owned files and provider-managed caches keep strictly separate deletion semantics.

---

## 8. Strict Separation from `transfer-*` & Integration with `music-sdk`

### 8.1 Hard Boundary Against `crates/transfer-*` (Metadata-Only Transfer)
The existing Import/Export Transfer Workbench (`crates/transfer-core`, `transfer-formats`, `transfer-provider-api`, `transfer-spotify`, `transfer-youtube`) handles **playlist & track metadata portability only** (`LibraryExport` v1.0.0 JSON, CSV, M3U8, Google Takeout).

- **Crate Dependency Lock:** None of `transfer-*` may depend on `music-offline` (verified via `cargo tree` and CI manifest assertions).
- **Vault Exclusion:** Offline vault directories, `.zlof` containers, VMK/CEK keys, offline manifests, and any provider-managed offline files are **never** discoverable, readable, exportable, or referenced as audio blobs inside the Transfer Workbench.
- **No Export / Transcode / Recording Surface:** `music-offline` exposes zero audio export, transcode-to-MP3/FLAC, or decoded PCM dump APIs.

### 8.2 Integration with Provider-Neutral MIT `crates/music-sdk`
`crates/music-sdk` enforces a compile-time `const _:` forbidden-dependency assertion (`crates/music-sdk/src/lib.rs:49-98`) banning `nmp-providers`, `nmp-auth`, `spotify`, `youtube`, `reqwest`, `keyring`, `oauth`, etc.

- Therefore, `music-sdk` MUST **NOT** depend on commercial offline adapters, HTTP clients, or provider OAuth code.
- If local-only offline container/state-machine primitives are later surfaced through `music-sdk`, they must be exposed via a strictly provider-neutral, network-free feature/sub-crate boundary preserving `music-sdk`'s 100% MIT license boundary and `const _:` compile-time invariant (`Gate A10`).
