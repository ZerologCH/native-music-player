//! Typed, secret-safe error definitions for `music-offline`.
//!
//! Error messages are designed to be structured and redacted so they never embed
//! raw encryption keys, OAuth tokens, or credentialed URLs.

use thiserror::Error;

use crate::lifecycle::OfflineItemState;

/// Unified error type returned by `music-offline` operations.
#[derive(Debug, Error)]
pub enum OfflineError {
    /// A commercial provider route was invoked without explicit written provider approval.
    #[error("provider approval required for `{provider}` ({policy_ref}): {reason}")]
    ProviderApprovalRequired {
        /// Canonical provider identifier.
        provider: String,
        /// Human-readable reason explaining the missing approval or scope.
        reason: String,
        /// Policy clause or governance document reference.
        policy_ref: String,
    },

    /// Provider is unsupported for offline operations in this context.
    #[error("offline operations are unsupported for provider `{provider}`: {reason}")]
    UnsupportedProvider {
        /// Canonical provider identifier.
        provider: String,
        /// Explanation for why the provider is unsupported.
        reason: String,
    },

    /// Attempted to access a provider disallowed by the active compiled edition.
    #[error("edition isolation violation: `{active_edition}` does not permit provider `{requested_provider}`")]
    EditionIsolationViolation {
        /// Compiled edition name.
        active_edition: String,
        /// Requested provider identifier.
        requested_provider: String,
    },

    /// Synthetic fixture provider strictly rejected a commercial or reserved provider ID.
    #[error("synthetic fixture provider rejected reserved/commercial provider id `{provider}`")]
    SyntheticFixtureProviderRejected {
        /// Rejected provider identifier.
        provider: String,
    },

    /// Attempted an illegal transition in the offline item lifecycle state machine.
    #[error("illegal offline state transition `{from:?}` -> `{to:?}`: {reason}")]
    InvalidStateTransition {
        /// Source state.
        from: OfflineItemState,
        /// Target state.
        to: OfflineItemState,
        /// Explanation of why the transition is forbidden.
        reason: String,
    },

    /// Playback or entitlement check was denied.
    #[error("entitlement denied for item `{item_id}` (state `{state:?}`): {reason}")]
    EntitlementDenied {
        /// Item identifier.
        item_id: String,
        /// Effective state after evaluation.
        state: OfflineItemState,
        /// Reason playback was denied.
        reason: String,
    },

    /// System wall-clock moved backwards relative to the last verified entitlement timestamp.
    #[error("clock rollback detected: observed {observed_now_utc} < last verified {last_verified_utc}; online refresh required")]
    ClockRollbackDetected {
        /// Last verified UTC epoch timestamp in seconds.
        last_verified_utc: i64,
        /// Observed current UTC epoch timestamp in seconds.
        observed_now_utc: i64,
    },

    /// An insecure or mock key store was supplied to a production vault runtime.
    #[error("insecure key store `{store_kind}` rejected in production mode; OS keyring or hardware keystore is required")]
    InsecureKeyStoreRejected {
        /// Identifier of the rejected key store implementation.
        store_kind: String,
    },

    /// Key storage backend error (never embeds raw key bytes).
    #[error("vault key store error: {message}")]
    KeyStoreError {
        /// Redacted error detail.
        message: String,
    },

    /// Authenticated encryption or decryption error.
    #[error("vault cryptographic verification failed: {message}")]
    VaultCryptoError {
        /// Failure category without exposing key material.
        message: String,
    },

    /// Vault container header, framing, AAD, ordering, or completeness is corrupted.
    #[error("vault container corrupted: {reason}")]
    VaultCorrupted {
        /// Structural or authentication corruption reason.
        reason: String,
    },

    /// A requested object, scope, or filesystem path violated path safety rules.
    #[error("unsafe path rejected: {reason}")]
    UnsafePath {
        /// Reason the path or identifier was rejected.
        reason: String,
    },

    /// A symlink was encountered inside or along a vault or manifest path.
    #[error("symlink rejected at `{path}`")]
    SymlinkRejected {
        /// Redacted path where the symlink was detected.
        path: String,
    },

    /// An attempt was made to export a protected vault file through a transfer/export workflow.
    #[error("export blocked for protected vault path `{path}`")]
    ExportBlocked {
        /// Redacted path that was blocked from export.
        path: String,
    },

    /// Account manifest file failed integrity verification or schema validation.
    #[error("offline manifest corrupted: {reason}")]
    ManifestCorrupted {
        /// Corruption detail.
        reason: String,
    },

    /// A job for the same `(provider, account, item)` is already queued or running.
    #[error("duplicate offline job rejected for item `{item_id}`")]
    DuplicateJob {
        /// Item identifier.
        item_id: String,
    },

    /// Bounded job queue reached maximum capacity.
    #[error("offline download queue is full (capacity {capacity})")]
    QueueFull {
        /// Maximum bounded queue size.
        capacity: usize,
    },

    /// Available disk space is insufficient before or during a write.
    #[error("insufficient disk space: required {required_bytes} bytes, available {available_bytes} bytes")]
    DiskFull {
        /// Required bytes including configured safety headroom.
        required_bytes: u64,
        /// Available bytes reported by the disk-space probe.
        available_bytes: u64,
    },

    /// User-configured storage budget would be exceeded.
    #[error("storage budget exceeded: used {used_bytes} + additional {additional_bytes} > budget {budget_bytes}")]
    StorageBudgetExceeded {
        /// Bytes currently used by the vault.
        used_bytes: u64,
        /// Bytes requested for the new object or chunk.
        additional_bytes: u64,
        /// User-configured storage budget in bytes.
        budget_bytes: u64,
    },

    /// Transfer blocked by mobile Wi-Fi-only, battery, or offline-mode constraints.
    #[error("offline transfer blocked by runtime constraint: {reason}")]
    ConstraintBlocked {
        /// Human-readable constraint reason.
        reason: String,
    },

    /// Provider signalled rate limiting with an explicit `Retry-After` window.
    #[error("provider rate limited; retry after {retry_after_secs}s")]
    RateLimited {
        /// Server-requested wait duration in seconds.
        retry_after_secs: u64,
    },

    /// Bounded timeout expired on an asynchronous operation.
    #[error("operation `{operation}` timed out after {timeout_ms}ms")]
    Timeout {
        /// Name of the timed-out operation.
        operation: String,
        /// Configured timeout bound in milliseconds.
        timeout_ms: u64,
    },

    /// Job was cancelled by user action or account wipe.
    #[error("offline job cancelled for item `{item_id}`")]
    Cancelled {
        /// Item identifier.
        item_id: String,
    },

    /// A provider or caller supplied a chunk exceeding the 64 KiB streaming bound.
    #[error("chunk size {size} bytes exceeds maximum bound of {max_size} bytes")]
    ChunkSizeExceeded {
        /// Observed chunk size in bytes.
        size: usize,
        /// Maximum allowed chunk size in bytes.
        max_size: usize,
    },

    /// Redacted filesystem or I/O error.
    #[error("I/O error during `{operation}`: {message}")]
    Io {
        /// Logical operation name.
        operation: String,
        /// Redacted error detail.
        message: String,
    },

    /// JSON or binary serialization/deserialization error.
    #[error("serialization error: {message}")]
    Serialization {
        /// Redacted error detail.
        message: String,
    },

    /// Item was not found in the manifest or vault.
    #[error("offline item `{item_id}` not found")]
    NotFound {
        /// Missing item identifier.
        item_id: String,
    },

    /// Transient failure eligible for bounded retry with backoff.
    #[error("transient offline error: {message}")]
    Transient {
        /// Redacted failure reason.
        message: String,
    },
}

impl OfflineError {
    /// Returns a compact, redacted error code suitable for manifest persistence
    /// and UI error badges without leaking secrets or filesystem paths.
    #[must_use]
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::ProviderApprovalRequired { .. } => "provider_approval_required",
            Self::UnsupportedProvider { .. } => "unsupported_provider",
            Self::EditionIsolationViolation { .. } => "edition_isolation_violation",
            Self::SyntheticFixtureProviderRejected { .. } => "synthetic_provider_rejected",
            Self::InvalidStateTransition { .. } => "invalid_state_transition",
            Self::EntitlementDenied { .. } => "entitlement_denied",
            Self::ClockRollbackDetected { .. } => "clock_rollback_detected",
            Self::InsecureKeyStoreRejected { .. } => "insecure_key_store_rejected",
            Self::KeyStoreError { .. } => "key_store_error",
            Self::VaultCryptoError { .. } => "vault_crypto_error",
            Self::VaultCorrupted { .. } => "vault_corrupted",
            Self::UnsafePath { .. } => "unsafe_path",
            Self::SymlinkRejected { .. } => "symlink_rejected",
            Self::ExportBlocked { .. } => "export_blocked",
            Self::ManifestCorrupted { .. } => "manifest_corrupted",
            Self::DuplicateJob { .. } => "duplicate_job",
            Self::QueueFull { .. } => "queue_full",
            Self::DiskFull { .. } => "disk_full",
            Self::StorageBudgetExceeded { .. } => "storage_budget_exceeded",
            Self::ConstraintBlocked { .. } => "constraint_blocked",
            Self::RateLimited { .. } => "rate_limited",
            Self::Timeout { .. } => "timeout",
            Self::Cancelled { .. } => "cancelled",
            Self::ChunkSizeExceeded { .. } => "chunk_size_exceeded",
            Self::Io { .. } => "io_error",
            Self::Serialization { .. } => "serialization_error",
            Self::NotFound { .. } => "not_found",
            Self::Transient { .. } => "transient_error",
        }
    }
}
