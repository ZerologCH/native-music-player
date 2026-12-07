use thiserror::Error;

use crate::types::ProviderId;

/// Core domain error type for `nmp-core`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// Two providers cannot be combined in the same playback queue under active policy.
    #[error("cannot combine providers {existing:?} and {incoming:?} in the same queue under current policy")]
    CrossProviderQueueNotAllowed {
        existing: ProviderId,
        incoming: ProviderId,
    },

    /// A provider or operation is blocked or not authorized by policy.
    #[error("policy denied for provider {provider:?}: {reason}")]
    PolicyDenied {
        provider: ProviderId,
        reason: String,
    },

    /// An index into the playback queue was out of bounds.
    #[error("queue index out of bounds: {index} (len: {len})")]
    QueueIndexOutOfBounds { index: usize, len: usize },

    /// The supplied URL is invalid or rejected by security validation (e.g. SSRF).
    #[error("invalid or unsafe URL: {0}")]
    InvalidUrl(String),

    /// The supplied local playlist path is invalid or attempts path traversal.
    #[error("invalid playlist path: {0}")]
    InvalidPlaylistPath(String),

    /// Failed to parse playlist data (M3U/M3U8/PLS).
    #[error("playlist parse error: {0}")]
    PlaylistParse(String),

    /// A stale or mismatched playback generation was rejected.
    #[error("stale playback generation: expected {expected}, got {actual}")]
    StaleGeneration { expected: u64, actual: u64 },
}
