//! `music-offline`: Provider-independent offline playback lifecycle, authenticated
//! AES-256-GCM streaming container vault, account-scoped transactional manifest, and
//! bounded power-aware scheduler for ZeroLog Music.
//!
//! # Architectural & Compliance Invariants
//! - **Zero `unsafe` code**: `#![forbid(unsafe_code)]` across the entire crate.
//! - **Zero commercial provider audio extraction or DRM bypass**: all commercial provider
//!   adapters compile only under isolated feature flags and strictly fail closed with
//!   [`OfflineError::ProviderApprovalRequired`] until explicit written provider approval
//!   and owner sign-off are recorded.
//! - **Zero custom cryptography**: authenticated encryption uses reviewed AES-256-GCM
//!   (`aes-gcm` crate) with unique OS CSPRNG 96-bit nonces per chunk and authenticated
//!   associated data (AAD) binding edition, provider, account, object, chunk index, and
//!   final-chunk framing.
//! - **Zero plaintext temp files**: chunks (`<= 64 KiB`) are encrypted directly to `0o600`
//!   `.part` files and atomically renamed; decryption verifies each chunk's GCM tag
//!   before yielding plaintext in bounded memory.
//! - **Zero network egress**: `music-offline` contains no HTTP client or network socket
//!   dependencies and cannot perform background network calls for disabled or unapproved routes.
//! - **Edition isolation**: `edition-youtube-proposal` and `edition-spotify-proposal` are
//!   mutually exclusive at compile time (`compile_error!`), and `edition-core` compiles
//!   zero commercial provider adapter symbols.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(all(
    feature = "edition-youtube-proposal",
    feature = "edition-spotify-proposal"
))]
compile_error!(
    "Edition isolation violation: `edition-youtube-proposal` and `edition-spotify-proposal` are mutually exclusive and cannot be enabled simultaneously."
);

#[cfg(all(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
compile_error!(
    "Edition isolation violation: `edition-youtube-proposal` cannot be combined with `edition-multi-gated` (which compiles Spotify adapter stubs)."
);

#[cfg(all(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
compile_error!(
    "Edition isolation violation: `edition-spotify-proposal` cannot be combined with `edition-multi-gated` (which compiles YouTube adapter stubs)."
);

/// Compile-time invariant proving `crates/music-offline/Cargo.toml` has zero HTTP client,
/// network socket, or unauthorized commercial provider extraction dependencies.
const _: () = {
    const fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
        if needle.is_empty() {
            return true;
        }
        if needle.len() > haystack.len() {
            return false;
        }
        let mut i = 0;
        while i <= haystack.len() - needle.len() {
            let mut j = 0;
            let mut matched = true;
            while j < needle.len() {
                if !haystack[i + j].eq_ignore_ascii_case(&needle[j]) {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
            i += 1;
        }
        false
    }

    const MANIFEST: &[u8] = include_bytes!("../Cargo.toml");
    const FORBIDDEN_DEPS: &[&[u8]] = &[
        b"reqwest",
        b"hyper",
        b"ureq",
        b"rspotify",
        b"librespot",
        b"rustube",
        b"yt-dlp",
        b"youtube-dl",
        b"nmp-providers",
        b"\"net\"",
        b"\"full\"",
    ];

    let mut idx = 0;
    while idx < FORBIDDEN_DEPS.len() {
        if contains_ascii_ci(MANIFEST, FORBIDDEN_DEPS[idx]) {
            panic!(
                "music-offline/Cargo.toml must not depend on HTTP/network clients or commercial extraction SDKs"
            );
        }
        idx += 1;
    }
};

use std::fmt;

use serde::{Deserialize, Serialize};

pub mod capability;
pub mod error;
pub mod lifecycle;
pub mod manifest;
pub mod provider;
pub mod redaction;
pub mod scheduler;
pub mod vault;

pub use capability::{
    normalize_provider_id, ApprovalEvidence, ApprovalStatus, CapabilityEvaluation,
    CapabilityPolicy, CapabilityRequest, OfflineCapability, ProviderScope, RightsScope,
    UntrustedCapabilityHints,
};
pub use error::OfflineError;
pub use lifecycle::{
    DeniedAction, EntitlementDecision, EntitlementRecord, OfflineItemState, TransitionError,
};
pub use manifest::{
    CrashRecoveryReport, ManifestEntry, ManifestPage, ManifestStats, OfflineManifestStore,
    MANIFEST_SCHEMA_VERSION,
};
#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
pub use provider::SpotifyApprovedOfflineAdapter;
#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
pub use provider::YouTubeApprovedPartnerAdapter;
pub use provider::{
    ChunkSource, ChunkStream, EntitlementGrant, OfflinePlayReport, OfflineProvider,
    PlayReportOutcome, RevocationOutcome, SyntheticFixtureProvider, SyntheticTrackSpec,
};
pub use redaction::{redact_path, redact_str, DiagnosticSummary, REDACTED_PLACEHOLDER};
pub use scheduler::{
    CoordinatorConfig, DiskSpaceProbe, OfflineCoordinator, OfflinePowerPolicy,
    OfflineProgressEvent, OfflineTransferConstraints, ProgressCoalescer, RetryPolicy,
    StorageBudgetConfig, SystemDiskSpaceProbe, CROSS_ACCOUNT_DEDUP_ALLOWED,
    DEFAULT_MAX_VAULT_BYTES, DEFAULT_MIN_FREE_DISK_BYTES,
};
pub use vault::{
    is_vault_path, EncryptedVault, InMemoryTestKeyStore, KeyScope, KeyStoreSecurityLevel,
    VaultDecryptReader, VaultHeader, VaultKey, VaultKeyStore, VaultObjectMetadata,
    VaultRuntimeMode, DEFAULT_CHUNK_SIZE, GCM_NONCE_LEN, GCM_TAG_LEN, MAX_CHUNK_SIZE,
    VAULT_DIR_NAME, VAULT_FILE_EXT, VAULT_FORMAT_VERSION, VAULT_KEY_LEN, VAULT_KEYRING_SERVICE,
    VAULT_MAGIC, VAULT_NO_EXPORT_MARKER,
};

/// Compiled edition identity of the `music-offline` crate.
///
/// Edition isolation ensures vault paths, manifest directories, key namespaces, and
/// compiled provider adapters never mix across distinct products.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActiveEdition {
    /// Local-first core edition: zero commercial provider adapter types compiled.
    Core,
    /// Isolated YouTube Music proposal edition (fail-closed pending written partner approval).
    YouTubeProposal,
    /// Isolated Spotify proposal edition (fail-closed pending written developer approval).
    SpotifyProposal,
    /// Internal test/audit multi-gated edition (both commercial adapters fail closed).
    MultiGated,
}

impl ActiveEdition {
    /// Returns the compile-time active edition determined by Cargo feature flags.
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(feature = "edition-multi-gated")]
        {
            Self::MultiGated
        }
        #[cfg(all(
            not(feature = "edition-multi-gated"),
            feature = "edition-spotify-proposal"
        ))]
        {
            Self::SpotifyProposal
        }
        #[cfg(all(
            not(feature = "edition-multi-gated"),
            not(feature = "edition-spotify-proposal"),
            feature = "edition-youtube-proposal"
        ))]
        {
            Self::YouTubeProposal
        }
        #[cfg(not(any(
            feature = "edition-multi-gated",
            feature = "edition-spotify-proposal",
            feature = "edition-youtube-proposal"
        )))]
        {
            Self::Core
        }
    }

    /// Stable lowercase identifier used for policy matching and directory namespacing.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::YouTubeProposal => "youtube-proposal",
            Self::SpotifyProposal => "spotify-proposal",
            Self::MultiGated => "multi-gated",
        }
    }

    /// Human-readable product edition label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Core => "ZeroLog Music Core",
            Self::YouTubeProposal => "ZeroLog Music Y (YouTube Proposal)",
            Self::SpotifyProposal => "ZeroLog Music S (Spotify Proposal)",
            Self::MultiGated => "ZeroLog Music Multi-Gated [Audit]",
        }
    }

    /// Returns `true` if this compiled edition permits routing a commercial provider
    /// adapter stub (which still fails closed unless explicit written approval exists).
    #[must_use]
    pub const fn permits_commercial_provider_stub(self, provider: &ProviderScope) -> bool {
        matches!(
            (self, provider),
            (_, ProviderScope::LocalOwned | ProviderScope::SyntheticFixture)
                | (Self::SpotifyProposal | Self::MultiGated, ProviderScope::Spotify)
                | (
                    Self::YouTubeProposal | Self::MultiGated,
                    ProviderScope::YouTubeMusic
                )
        )
    }
}

impl fmt::Display for ActiveEdition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
