# ZeroLog Music — Native Desktop SDK Guide (`docs/sdk/SDK_GUIDE.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gate:** **Gate A8** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)) · Coupled Master Gates: **G0, G6** ([`docs/RELEASE_GATES.md`](../RELEASE_GATES.md))  
**Related Documents:** [`COMPATIBILITY_MATRIX.md`](COMPATIBILITY_MATRIX.md) · [`docs/INTERNAL_CONTRACT.md`](../INTERNAL_CONTRACT.md) · [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`LICENSE`](../../LICENSE) · [`LEGAL.md`](../../LEGAL.md) · [`THIRD_PARTY_SERVICES.md`](../../THIRD_PARTY_SERVICES.md) · [`deny.toml`](../../deny.toml) · [`docs/performance/1GB_RAM_TEST_PLAN.md`](../performance/1GB_RAM_TEST_PLAN.md)

> ### Implementation Status Transparency (Gate A8 — 2026-12-08)
> ZeroLog Music's underlying modular MIT workspace crates (`nmp-core`, `nmp-audio`, `nmp-gpu`, `nmp-storage`, `nmp-auth`, `nmp-platform`, `nmp-providers`, `nmp-ui`, and the `transfer-*` family) are implemented and actively tested inside this workspace ([`Cargo.toml`](../../Cargo.toml), [`docs/INTERNAL_CONTRACT.md`](../INTERNAL_CONTRACT.md)).
> The unified external facade crate **`music-sdk`** (re-exporting a stable, versioned developer surface with a standalone `examples/minimal-1gb-player` demo) is currently **`IN_PROGRESS`** under **Gate A8**. Every code example below strictly matches the real workspace contracts (`PlayerActor`, `PolicyGate`, `AudioEngine`, `Storage`, `RepaintPolicy`, `TextureCache`, `MediaSessionBridge`) and clearly notes where the `music-sdk` facade re-export is pending Gate A8 crate packaging and rustdoc CI verification.

---

## 1. `music-sdk` Architecture & Modular Feature Matrix

`music-sdk` is a **100% native Rust, zero-telemetry, zero-Electron** desktop music-player SDK built over ZeroLog's decoupled MIT crates. Downstream applications select only the capabilities they need so even a 1 GB RAM Linux appliance can link a tiny, deterministic audio + SQLite FTS5 + `wgpu`/AccessKit binary with zero commercial streaming bloat.

```text
  Downstream Native App (Rust binary / minimal 1 GB player / custom shell)
        │
        ▼
  ┌─────────────────────────────────────────────────────────────────────────┐
  │  music-sdk  (Unified Facade Crate — 100% MIT — Gate A8)                 │
  │                                                                         │
  │  [core]          nmp-core      PlayerActor, Queue, PolicyGate, Lease    │
  │  [local-audio]   nmp-audio     Symphonia 0.5.4, SpscRingBuf, 10-Band EQ │
  │  [sqlite-fts5]   nmp-storage   Bundled SQLite WAL + FTS5 + CoverCache   │
  │  [gpu-wgpu]      nmp-gpu       iGPU-first select, RepaintPolicy, LRU    │
  │  [platform]      nmp-platform  SMTC/MPRIS/NowPlaying, SingleInstance    │
  │  [keyring]       nmp-auth      PKCE S256, SecretString, OS Keyring      │
  │  [ui-egui]       nmp-ui        Unified AppViewModel, Swiss Console      │
  │  [transfer]      transfer-*    Canonical JSON v1.0, CSV, M3U8, Matcher  │
  └─────────────────────────────────────────────────────────────────────────┘
```

### 1.1 Cargo Feature Flags (Opt-In, Fail-Closed by Default)

| Feature Flag | Default? | Pulls In | Purpose & Footprint Impact |
| --- | :---: | --- | --- |
| `local-audio` | **Yes** | `nmp-core`, `nmp-audio` (Symphonia pure-Rust FLAC/MP3/AAC/OGG/WAV + 10-band EQ + ReplayGain) | Core offline playback & lock-free SPSC audio pipeline (`0` network calls) |
| `sqlite-fts5` | **Yes** | `nmp-storage` (`rusqlite` bundled SQLite WAL + FTS5) | Partitioned `(provider_id, account_id)` 100k-track index & bounded cover cache |
| `cpal-output` | No (opt-in) | `nmp-audio/cpal-output` | Native OS hardware audio output (WASAPI / PipeWire / PulseAudio / ALSA / CoreAudio) |
| `os-keyring` | No (opt-in) | `nmp-auth/os-keyring` | Windows Credential Manager, Linux Secret Service, macOS Keychain (zero plaintext fallback) |
| `gpu-wgpu` | No (opt-in) | `nmp-gpu` (`wgpu` 24) | iGPU-first adapter selection, `0 Hz` idle `RepaintPolicy`, bounded `TextureCache` |
| `ui-egui` | No (opt-in) | `nmp-ui`, `egui` 0.31, `eframe` (`accesskit`) | Concept A Swiss Console widgets, virtualized 100k lists, AccessKit accessibility tree |
| `media-session` | No (opt-in) | `nmp-platform` | OS media transport controls (SMTC / MPRIS / Now Playing contract), opt-in tray, single-instance |
| `transfer-offline` | No (opt-in) | `transfer-core`, `transfer-formats` | Lazy-initialized lossless `LibraryExport` v1.0.0 JSON, OWASP CSV, M3U8, Takeout ZIP, local matcher |
| `eco-1gb-profile` | No (opt-in) | Runtime preset constants | Enforces `<= 8 MiB` `TextureCache`, `cache_size = -2000` (`2 MiB`) SQLite, `mmap_size = 0`, `1 Hz` playback tick, `TOKIO_WORKER_THREADS=1` |
| `providers-self-hosted` | No (opt-in) | `nmp-providers` (`Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp` handoff) | Zero commercial streaming APIs; zero third-party client IDs or OAuth gates |

> **Compile-Time Isolation Invariant:** `music-sdk` **NEVER** bundles third-party commercial OAuth client IDs, commercial streaming SDK binaries, embedded browser engines, or stream extractors (`yt-dlp` / `Piped` / InnerTube / `librespot`). Any downstream app adding an authorized commercial provider MUST obey [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) and pass explicit `PolicyGate` / `PlaybackDomain` checks.

---

## 2. Quickstart: Zero-Telemetry Local Player in Rust

### 2.1 `Cargo.toml`

```toml
[package]
name = "my-native-player"
version = "0.1.0"
edition = "2021"
rust-version = "1.81"

[dependencies]
# Target Gate A8 unified facade crate (once crates/music-sdk lands in workspace):
# music-sdk = { version = "0.2", features = ["local-audio", "sqlite-fts5", "cpal-output", "media-session"] }

# Direct underlying workspace crates available today (verified against Cargo.toml & docs/INTERNAL_CONTRACT.md):
nmp-core = { path = "../native-music-player/crates/core" }
nmp-audio = { path = "../native-music-player/crates/audio", features = ["cpal-output"] }
nmp-storage = { path = "../native-music-player/crates/storage" }
nmp-gpu = { path = "../native-music-player/crates/gpu" }
nmp-platform = { path = "../native-music-player/crates/platform" }
anyhow = "1.0"
```

### 2.2 Minimal Headless / Core Engine Bootstrap (`src/main.rs`)

```rust
use anyhow::Result;
use nmp_audio::{AudioEngine, TenBandEq};
use nmp_core::{
    AccountId, ArtworkRef, MultiServicePolicy, PlaybackBackend, PlayerActor, PlayerCommand,
    PolicyGate, ProviderId, Track, TrackRef,
};
use nmp_gpu::{GpuPreference, RepaintPolicy, TextureCache};
use nmp_platform::{default_media_session, MediaMetadata, MediaPlaybackStatus};
use nmp_storage::Storage;

fn main() -> Result<()> {
    // 1. Open partitioned local SQLite WAL + FTS5 database (zero telemetry, zero network).
    let storage = Storage::open_in_memory()?;

    // 2. Initialize deterministic state machine + explicit local policy gate.
    let mut actor = PlayerActor::new();
    let local_gate = PolicyGate::default_for(ProviderId::Local);
    assert!(MultiServicePolicy::can_apply_dsp(
        &local_gate,
        PlaybackBackend::NativeAuthorized
    ));

    // 3. Enforce strict iGPU-first + 0 Hz idle render-on-demand + bounded artwork LRU.
    let _gpu_pref = GpuPreference::Auto;
    let _repaint = RepaintPolicy::new(); // Wait (0 FPS) when idle or minimized
    let _textures = TextureCache::new(8 * 1024 * 1024); // 8 MiB Eco / 1 GB RAM cap

    // 4. Queue and play a local track through PlayerActor (single exclusive PlaybackLease).
    let track = Track {
        id: TrackRef {
            provider: ProviderId::Local,
            account_scope: AccountId::local_default(),
            opaque_id: "track-001".to_owned(),
        },
        title: "Alpine Nocturne".to_owned(),
        artist: "ZeroLog Test Ensemble".to_owned(),
        album: "Acoustic Sketches Vol. 1".to_owned(),
        album_artist: None,
        track_number: Some(1),
        disc_number: Some(1),
        duration_ms: 215_000,
        year: Some(2026),
        genre: Some("Ambient".to_owned()),
        artwork: ArtworkRef::None,
        codec: Some("FLAC".to_owned()),
        sample_rate_hz: Some(48_000),
        bitrate_kbps: Some(980),
        external_url: None,
        attribution: None,
        replay_gain_db: None,
    };

    let events = actor.apply_command(PlayerCommand::PlayTrack(track.clone()), &local_gate);
    let media_session = default_media_session();
    media_session.set_metadata(&MediaMetadata::from_track(&track));
    media_session.set_status(MediaPlaybackStatus::Playing, 0);

    // 5. Real-time CPU audio engine + 10-band biquad EQ (never runs on commercial streams).
    let mut eq = TenBandEq::default();
    eq.enabled = true;
    let _engine = AudioEngine::default();
    let _ = (storage, events, eq);
    Ok(())
}
```

---

## 3. Strict MIT License Boundary (What MIT Covers vs. What MIT NEVER Grants)

ZeroLog Music's repository license ([`LICENSE`](../../LICENSE)) is **MIT**, but downstream integrators MUST strictly respect the legal boundary documented in [`LEGAL.md`](../../LEGAL.md) and [`THIRD_PARTY_SERVICES.md`](../../THIRD_PARTY_SERVICES.md):

| Asset / Artifact Category | License / Governing Terms | Covered by ZeroLog's MIT License? | Downstream Integrator Obligations |
| --- | --- | :---: | --- |
| **ZeroLog-Authored Rust Code & Docs** (`music-sdk`, `nmp-*`, `transfer-*`, `apps/desktop`, `apps/mobile`, `sbom/generate-sbom.mjs`) | **MIT License** (`LICENSE`) | **YES** | Preserve copyright & MIT permission notice (`Copyright (c) 2026 ZeroLog`). |
| **Permissive Upstream Rust Crates** (`egui`, `eframe`, `wgpu`, `tokio`, `reqwest`, `keyring`, `rusqlite`, `cpal`, `oboe`, `serde`) | `MIT`, `Apache-2.0`, `BSD-2/3-Clause`, `ISC`, `Zlib`, `CC0-1.0` | **NO** *(Governed by respective upstream permissive licenses)* | Retain upstream notices & CycloneDX SBOM; enforced by [`deny.toml`](../../deny.toml). |
| **Unmodified `symphonia` Audio Decoders (`0.5.4`)** | **MPL-2.0** (file-level weak copyleft) | **NO** *(Upstream MPL-2.0)* | **MPL-2.0 §3.2:** Keep exact upstream crate version and source reference publicly accessible via `Cargo.lock` + SBOM; any modifications to `symphonia` source files themselves must remain MPL-2.0. |
| **Bundled UI Fonts (`Figtree`, `JetBrains Mono`, `Inter`)** | **SIL Open Font License 1.1 (`OFL-1.1`)** | **NO** *(Upstream OFL-1.1)* | Retain OFL-1.1 license/attribution when bundling fonts; fonts cannot be sold standalone. |
| **Third-Party Provider SDKs** (Spotify Web Playback SDK, Apple MusicKit, TIDAL SDK, YouTube IFrame Player API) | Proprietary Provider SDK Agreements & ToS | **STRICTLY EXCLUDED** | `music-sdk` grants **ZERO** rights to redistribute, wrap, bypass, or embed commercial provider SDKs. Integrators must contract directly with each provider. |
| **Third-Party Provider APIs, Client IDs & Quotas** (Spotify Web API / Extended Quota, YouTube Data API v3 / Audit, Google Data Portability API) | Provider Developer Policies & Terms | **STRICTLY EXCLUDED** | Integrators must register their own developer applications, obtain their own OAuth verification/quotas/written approvals, and obey all §III.5/§III.7/§III.11/§III 3.13/RMF clauses. |
| **User Credentials, OAuth Tokens & Session State** | User-owned personal data (GDPR / FADP / Google Limited Use) | **STRICTLY EXCLUDED** | Must reside exclusively in OS Keyring / Keystore (`nmp-auth`), zero plaintext disk fallback, zero ZeroLog/third-party telemetry, immediate wipe on Disconnect or HTTP `401`. |
| **Musical Recordings, Streams, Album Artwork & Metadata** | Respective Copyright & Rights Holders | **STRICTLY EXCLUDED** | Zero rights conveyed; integrators must never cache commercial streams, strip DRM/ads, or violate metadata TTL caps (`24 h` Spotify / `30 d` YouTube). |
| **Third-Party Trademarks & Brand Assets** (Spotify, YouTube, Apple, VLC, etc.) | Exclusive Property of Trademark Owners | **STRICTLY EXCLUDED** | Use factual attribution links and original neutral branding only; include explicit non-affiliation notice. |

---

## 4. API Stability, SemVer & Deprecation Policy

### 4.1 Versioning Contract

1. **Pre-`1.0` (`0.x.y`, Current Phase — `0.2.x`):**
   - **Minor bump (`0.x+1.0`):** May introduce breaking API changes across `music-sdk` and `nmp-*` crates; every breaking change MUST be documented with before/after migration guidance in [`CHANGELOG.md`](../../CHANGELOG.md).
   - **Patch bump (`0.x.y+1`):** Strictly backwards-compatible bug fixes, compliance hardening, performance improvements, and security patches.
2. **Post-`1.0` (`1.0.0+`):**
   - Strict **Semantic Versioning 2.0.0** (`MAJOR.MINOR.PATCH`).
   - CI enforces API breakage checks via `cargo-semver-checks` on every pull request modifying `music-sdk` public items.
   - Public enums that evolve with OS or provider capabilities (`ProviderId`, `PolicyStatus`, `PlaybackBackend`, `PlayerEvent`, `PlatformEvent`, `TransferError`) carry `#[non_exhaustive]` so additive variants never break downstream matches.
3. **Minimum Supported Rust Version (MSRV):**
   - Workspace MSRV is pinned in [`Cargo.toml`](../../Cargo.toml) (`rust-version = "1.81"`).
   - Raising MSRV is treated as a **minor-version change** (never in a patch release) and announced at least one minor release in advance.
4. **Deprecation Policy:**
   - Removed public items in `1.0+` MUST carry `#[deprecated(since = "x.y.0", note = "Use ... instead")]` for at least **two consecutive minor releases** (or 6 months, whichever is longer) before removal in the next major release.
   - **Security & Compliance Exception:** Any API surface found to violate security invariants or third-party provider Terms of Service (e.g., plaintext token storage, hidden playback, unofficial extractors) may be removed immediately in a security patch with an urgent migration advisory.

---

## 5. Dependency Audit, Supply-Chain Security & CycloneDX 1.5 SBOM Integration

Every release of `music-sdk` and every downstream application built on it MUST pass the repository's reproducible supply-chain verification chain:

### 5.1 Mandatory Local & CI Audit Commands

```bash
# 1. Enforce exact Cargo.lock pinning (zero floating transitive upgrades)
cargo check --workspace --locked
cargo test --workspace --locked

# 2. Enforce license allowlist, zero wildcard deps, crates.io-only sources & advisories
#    Policy file: deny.toml (permits MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode, MPL-2.0, CC0, BSL, Unlicense)
cargo deny check

# 3. Scan Cargo.lock against the RustSec Advisory Database
cargo audit

# 4. Generate deterministic CycloneDX 1.5 SBOM (zero external npm packages required)
node sbom/generate-sbom.mjs --strict
```

### 5.2 Integrating ZeroLog's SBOM in Downstream Builds

- `sbom/generate-sbom.mjs` parses `Cargo.toml` + `Cargo.lock` (and `web/package-lock.json` when present) to emit a deterministic, code-point-sorted **CycloneDX 1.5 JSON** (`sbom/sbom.cdx.json`) containing:
  - Package URLs (`pkg:cargo/<name>@<version>`) for every workspace and transitive crate
  - Exact `SHA-256` checksums from `Cargo.lock`
  - Dependency graph edges and deterministic content-derived RFC 4122 UUID `serialNumber`
- Downstream SDK consumers shipping release binaries SHOULD generate an application-level CycloneDX 1.5 SBOM from their own `Cargo.lock`, attach `SHA256SUMS.txt`, and preserve the `symphonia` (`MPL-2.0`) and font (`OFL-1.1`) attributions in their third-party notices file.

---

## 6. Minimal 1 GB RAM Demo App Guide (`Eco` Profile / Gate A1 & A8)

To verify `music-sdk` (and `ZeroLog Music Core`) on the **`1 GB` (`1,024 MiB`) total system RAM** lightweight Linux floor ([`docs/performance/1GB_RAM_TEST_PLAN.md`](../performance/1GB_RAM_TEST_PLAN.md)), build with minimal features and strict memory bounds:

### 6.1 Build Configuration (Zero Commercial Bloat, Minimal Binary Size)

```bash
# Minimal Core Edition release build (Local + Radio only; zero Spotify/YouTube/bridge compiled)
cargo build --release --locked \
  -p native-music-player \
  --no-default-features \
  --features edition-core,cpal-output,os-keyring

# Target Gate A8 minimal SDK example (once crates/music-sdk lands):
# cargo build --release --locked -p music-sdk --example minimal-1gb-player \
#   --no-default-features --features local-audio,sqlite-fts5,cpal-output,eco-1gb-profile
```

Workspace `[profile.release]` (`Cargo.toml:69-74`) already enforces compact, fast native code generation:
- `opt-level = 3`
- `lto = "thin"`
- `codegen-units = 1`
- `strip = "symbols"`
- `panic = "abort"`

### 6.2 Mandatory 1 GB RAM Runtime Budgets & Tuning Checklist

| Subsystem | Standard Desktop Setting | Minimal 1 GB RAM (`Eco`) Setting | Native Memory Protection |
| --- | --- | --- | --- |
| **Async Worker Threads** | Default host cores | `TOKIO_WORKER_THREADS=1` | Eliminates unnecessary per-thread stacks & allocator arenas |
| **Artwork GPU/RGBA8 Cache** | `TextureCache::default()` (`32 MiB`, `96` textures) | `TextureCache::new(8 * 1024 * 1024)` (`<= 8 MiB`, `<= 24` textures, max `256x256` thumbnails) | Caps worst-case decoded artwork RAM + iGPU shared memory |
| **SQLite Page & Mmap Cache** | `WAL`, `cache_size = -8000` (`8 MiB`) | `WAL`, `PRAGMA cache_size = -2000` (`2 MiB`), `PRAGMA mmap_size = 0`, `PRAGMA temp_store = FILE` | Prevents SQLite mmap/page-cache from inflating RSS on 100k libraries |
| **UI Render Cadence** | `Automatic` (`0 Hz` idle, `2 Hz` play tick, VSync) | `Eco` (`0 Hz` idle, `1 Hz` play tick, `30–60 Hz` cap, `reduced_motion = true`, OKLCH tint OFF) | Holds **`<= 0.1%` idle CPU** and `idle_repaint_count == 0` |
| **Transfer Subsystem** | Lazy `Option<Box<TransferSession>> = None` | Lazy `None` at boot; dropped immediately after export/import finishes | Guarantees `0 MiB` idle overhead when unused |
| **Target Native Component Budgets** | Same strict budgets | **Idle `<= 30 MiB`** · **Loaded `<= 60 MiB`** · **Playback `<= 100 MiB`** · **Idle CPU `<= 0.1%`** | Verified under [`docs/performance/1GB_RAM_TEST_PLAN.md`](../performance/1GB_RAM_TEST_PLAN.md) (`NOT TESTED — REQUIRES 1 GiB LINUX VM / PHYSICAL HARDWARE`) |
