//! Error types for `transfer-core`.

use thiserror::Error;

/// Core error type for schema validation, matching, job state machine,
/// atomic journal persistence, and rate-limit scheduling.
#[derive(Debug, Error)]
pub enum TransferError {
    #[error("invalid transfer schema: {0}")]
    InvalidSchema(String),

    #[error("unsupported schema version '{found}' (supported major version: {supported_major}.x)")]
    UnsupportedSchemaVersion { found: String, supported_major: u32 },

    #[error("validation error: {0}")]
    Validation(String),

    #[error("replace write mode requires explicit user confirmation (replace_confirmed = true)")]
    ReplaceConfirmationRequired,

    #[error("secret or prohibited sensitive data detected in transfer payload: {0}")]
    SecretLeakDetected(String),

    #[error("invalid job phase transition from {from:?} to {to:?}")]
    InvalidStateTransition { from: String, to: String },

    #[error("destination playlist was modified concurrently: {0}")]
    ConcurrentDestinationEdit(String),

    #[error("journal I/O error: {0}")]
    JournalIo(#[from] std::io::Error),

    #[error("journal serialization/deserialization error: {0}")]
    JournalCodec(#[from] serde_json::Error),

    #[error("rate limited by provider (retry after {retry_after_secs:?}s)")]
    RateLimited { retry_after_secs: Option<u64> },

    #[error("authentication unauthorized after refresh retry")]
    Unauthorized,

    #[error("permanent provider forbidden/revoked error: {0}")]
    Forbidden(String),

    #[error("provider quota exhausted (known reset: {reset_at:?}): {message}")]
    QuotaExhausted { reset_at: Option<String>, message: String },

    #[error("transfer job cancelled")]
    Cancelled,

    #[error("transfer job paused: {0}")]
    Paused(String),

    #[error("provider error: {0}")]
    Provider(String),
}
