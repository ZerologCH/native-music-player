//! Transfer-only provider API error types and scheduler signal conversion.

use thiserror::Error;
use transfer_core::RateLimitSignal;

/// Error type returned by [`crate::TransferProvider`] implementations.
#[derive(Debug, Error)]
pub enum ProviderApiError {
    #[error("provider rate limited (retry_after_secs={retry_after_secs:?})")]
    RateLimited { retry_after_secs: Option<u64> },

    #[error("unauthorized (HTTP 401): {0}")]
    Unauthorized(String),

    #[error("forbidden or revoked access (HTTP 403): {0}")]
    Forbidden(String),

    #[error("provider quota exhausted (reset_at={reset_at:?}): {message}")]
    QuotaExhausted {
        reset_at: Option<String>,
        message: String,
    },

    #[error("operation blocked by provider policy or platform limits ({policy_ref}): {reason}")]
    Blocked { reason: String, policy_ref: String },

    #[error("operation not supported by provider: {0}")]
    NotSupported(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("request timed out or response lost: {0}")]
    Timeout(String),

    #[error("network/transport error: {0}")]
    Network(String),

    #[error("invalid or unexpected provider response: {0}")]
    InvalidResponse(String),

    #[error("invalid transfer input: {0}")]
    InvalidInput(String),
}

impl ProviderApiError {
    /// Converts a provider error into a [`RateLimitSignal`] for [`transfer_core::RateLimitScheduler`].
    /// Returns `None` for non-retryable caller/policy errors (`Blocked`, `NotSupported`, `InvalidInput`, `NotFound`).
    pub fn to_rate_limit_signal(&self) -> Option<RateLimitSignal> {
        match self {
            Self::RateLimited { retry_after_secs } => Some(RateLimitSignal::RateLimited429 {
                retry_after_secs: *retry_after_secs,
            }),
            Self::Unauthorized(_) => Some(RateLimitSignal::Unauthorized401),
            Self::Forbidden(reason) => Some(RateLimitSignal::Forbidden403 {
                reason: reason.clone(),
            }),
            Self::QuotaExhausted { reset_at, message } => Some(RateLimitSignal::QuotaExhausted {
                reset_at: reset_at.clone(),
                message: message.clone(),
            }),
            Self::Timeout(msg) => Some(RateLimitSignal::TransientError {
                status: Some(504),
                message: msg.clone(),
            }),
            Self::Network(msg) => Some(RateLimitSignal::TransientError {
                status: None,
                message: msg.clone(),
            }),
            Self::InvalidResponse(msg) => Some(RateLimitSignal::TransientError {
                status: Some(502),
                message: msg.clone(),
            }),
            Self::Blocked { .. }
            | Self::NotSupported(_)
            | Self::NotFound(_)
            | Self::InvalidInput(_) => None,
        }
    }

    /// Returns `true` when the request outcome on the server is uncertain (e.g. lost response / timeout)
    /// and reconcile-before-retry MUST inspect the destination snapshot before re-submitting.
    pub fn requires_reconciliation(&self) -> bool {
        matches!(self, Self::Timeout(_) | Self::Network(_) | Self::InvalidResponse(_))
    }
}
