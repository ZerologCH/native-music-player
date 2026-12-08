//! Rate-limit and fault-handling scheduler for transfer operations.
//!
//! Enforces:
//! - Strict adherence to HTTP `429 Retry-After` headers.
//! - Bounded exponential backoff with deterministic jitter (zero flaky randomness).
//! - Single `401` token refresh attempt per request (prevents infinite auth loops).
//! - Immediate permanent abort on `403` forbidden / revoked credentials.
//! - Clean pause on provider quota exhaustion without fabricating unknown reset times.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::TransferError;

/// Configuration for [`RateLimitScheduler`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitConfig {
    /// Maximum retry attempts per logical request for transient / `429` failures.
    pub max_retries: u32,
    /// Initial exponential backoff delay in milliseconds when `Retry-After` is absent.
    pub base_backoff_ms: u64,
    /// Upper bound for computed exponential backoff in milliseconds.
    pub max_backoff_ms: u64,
    /// If a server requests a `Retry-After` longer than this threshold (seconds),
    /// pause the job cleanly instead of holding the worker thread open.
    pub max_inline_retry_after_secs: u64,
    /// Deterministic jitter seed (reproducible across runs and tests).
    pub jitter_seed: u64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            max_retries: 5,
            base_backoff_ms: 500,
            max_backoff_ms: 60_000,
            max_inline_retry_after_secs: 300,
            jitter_seed: 0x5A45_524F_4C4F_4731,
        }
    }
}

/// Provider failure signal fed into [`RateLimitScheduler::handle_signal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RateLimitSignal {
    /// HTTP 429 Too Many Requests, optionally accompanied by `Retry-After` seconds.
    RateLimited429 { retry_after_secs: Option<u64> },
    /// HTTP 401 Unauthorized (expired access token).
    Unauthorized401,
    /// HTTP 403 Forbidden or revoked consent (non-quota permanent failure).
    Forbidden403 { reason: String },
    /// Provider daily/periodic quota exhausted. `reset_at` MUST be `None` if unknown!
    QuotaExhausted {
        reset_at: Option<String>,
        message: String,
    },
    /// Network timeout, connection reset, or HTTP 5xx transient server error.
    TransientError {
        status: Option<u16>,
        message: String,
    },
}

/// Deterministic decision returned by [`RateLimitScheduler::handle_signal`].
#[derive(Debug)]
pub enum SchedulerAction {
    /// Wait the exact duration and retry the operation.
    RetryAfter(Duration),
    /// Invoke the provider's token-refresh hook ONCE and immediately retry.
    RefreshTokenOnce,
    /// Transition job to `AwaitingQuota` and checkpoint without guessing unknown reset times.
    PauseForQuota {
        reset_at: Option<String>,
        message: String,
    },
    /// Server requested a wait longer than `max_inline_retry_after_secs`; pause & checkpoint.
    PauseForLongBackoff { wait: Duration },
    /// Permanent failure — stop retrying immediately.
    AbortPermanent(TransferError),
}

impl PartialEq for SchedulerAction {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::RetryAfter(a), Self::RetryAfter(b)) => a == b,
            (Self::RefreshTokenOnce, Self::RefreshTokenOnce) => true,
            (
                Self::PauseForQuota {
                    reset_at: r1,
                    message: m1,
                },
                Self::PauseForQuota {
                    reset_at: r2,
                    message: m2,
                },
            ) => r1 == r2 && m1 == m2,
            (Self::PauseForLongBackoff { wait: a }, Self::PauseForLongBackoff { wait: b }) => {
                a == b
            }
            (Self::AbortPermanent(a), Self::AbortPermanent(b)) => a.to_string() == b.to_string(),
            _ => false,
        }
    }
}

/// Stateful per-operation rate-limit & retry decision engine.
#[derive(Debug, Clone)]
pub struct RateLimitScheduler {
    config: RateLimitConfig,
    attempt: u32,
    refreshed_once: bool,
    total_retries: u64,
    total_waited_ms: u64,
}

impl RateLimitScheduler {
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            config,
            attempt: 0,
            refreshed_once: false,
            total_retries: 0,
            total_waited_ms: 0,
        }
    }

    pub fn config(&self) -> &RateLimitConfig {
        &self.config
    }

    pub fn current_attempt(&self) -> u32 {
        self.attempt
    }

    pub fn total_retries(&self) -> u64 {
        self.total_retries
    }

    pub fn total_waited_ms(&self) -> u64 {
        self.total_waited_ms
    }

    /// Resets per-request retry & refresh counters after a successful call.
    pub fn on_success(&mut self) {
        self.attempt = 0;
        self.refreshed_once = false;
    }

    /// Evaluates a failure signal and returns the next deterministic scheduling action.
    pub fn handle_signal(&mut self, signal: RateLimitSignal) -> SchedulerAction {
        match signal {
            RateLimitSignal::Forbidden403 { reason } => {
                SchedulerAction::AbortPermanent(TransferError::Forbidden(reason))
            }
            RateLimitSignal::QuotaExhausted { reset_at, message } => {
                // Never guess or fabricate a reset timestamp when the provider doesn't give one.
                let clean_reset = reset_at.filter(|s| !s.trim().is_empty());
                SchedulerAction::PauseForQuota {
                    reset_at: clean_reset,
                    message,
                }
            }
            RateLimitSignal::Unauthorized401 => {
                if !self.refreshed_once {
                    self.refreshed_once = true;
                    SchedulerAction::RefreshTokenOnce
                } else {
                    SchedulerAction::AbortPermanent(TransferError::Unauthorized)
                }
            }
            RateLimitSignal::RateLimited429 { retry_after_secs } => {
                if self.attempt >= self.config.max_retries {
                    return SchedulerAction::AbortPermanent(TransferError::RateLimited {
                        retry_after_secs,
                    });
                }
                self.attempt += 1;
                self.total_retries += 1;

                if let Some(secs) = retry_after_secs {
                    let wait = Duration::from_secs(secs);
                    if secs > self.config.max_inline_retry_after_secs {
                        return SchedulerAction::PauseForLongBackoff { wait };
                    }
                    self.total_waited_ms = self.total_waited_ms.saturating_add(secs * 1_000);
                    SchedulerAction::RetryAfter(wait)
                } else {
                    let wait = self.compute_backoff_with_jitter(self.attempt);
                    self.total_waited_ms =
                        self.total_waited_ms.saturating_add(wait.as_millis() as u64);
                    SchedulerAction::RetryAfter(wait)
                }
            }
            RateLimitSignal::TransientError { status, message } => {
                if self.attempt >= self.config.max_retries {
                    let detail = match status {
                        Some(code) => format!("HTTP {code}: {message}"),
                        None => message,
                    };
                    return SchedulerAction::AbortPermanent(TransferError::Provider(detail));
                }
                self.attempt += 1;
                self.total_retries += 1;
                let wait = self.compute_backoff_with_jitter(self.attempt);
                self.total_waited_ms =
                    self.total_waited_ms.saturating_add(wait.as_millis() as u64);
                SchedulerAction::RetryAfter(wait)
            }
        }
    }

    /// Computes bounded exponential backoff (`base * 2^(attempt - 1)`) plus deterministic
    /// `[0%, 25%]` jitter derived via SplitMix64 mixing on `(jitter_seed, attempt, total_retries)`.
    fn compute_backoff_with_jitter(&self, attempt: u32) -> Duration {
        let shift = attempt.saturating_sub(1).min(20);
        let exp = self
            .config
            .base_backoff_ms
            .saturating_mul(1u64 << shift)
            .min(self.config.max_backoff_ms);
        let jitter_range = (exp / 4).max(1);
        let hash = splitmix64(
            self.config
                .jitter_seed
                .wrapping_add(u64::from(attempt).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                .wrapping_add(self.total_retries),
        );
        let jitter = hash % (jitter_range + 1);
        let bounded = exp.saturating_add(jitter).min(self.config.max_backoff_ms);
        Duration::from_millis(bounded)
    }
}

/// Parses an HTTP `Retry-After` header value (integer seconds) safely.
pub fn parse_retry_after_header(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs);
    }
    // RFC 7231 HTTP-date support via chrono RFC 2822 fallback
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(trimmed) {
        let now = chrono::Utc::now();
        let diff = dt.with_timezone(&chrono::Utc).signed_duration_since(now);
        return Some(diff.num_seconds().max(0) as u64);
    }
    None
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_429_retry_after_and_pauses_on_long_wait() {
        let mut sched = RateLimitScheduler::new(RateLimitConfig {
            max_retries: 3,
            max_inline_retry_after_secs: 60,
            ..Default::default()
        });
        assert_eq!(
            sched.handle_signal(RateLimitSignal::RateLimited429 {
                retry_after_secs: Some(17)
            }),
            SchedulerAction::RetryAfter(Duration::from_secs(17))
        );
        assert_eq!(
            sched.handle_signal(RateLimitSignal::RateLimited429 {
                retry_after_secs: Some(600)
            }),
            SchedulerAction::PauseForLongBackoff {
                wait: Duration::from_secs(600)
            }
        );
    }

    #[test]
    fn allows_exactly_one_401_refresh_per_request() {
        let mut sched = RateLimitScheduler::new(RateLimitConfig::default());
        assert_eq!(
            sched.handle_signal(RateLimitSignal::Unauthorized401),
            SchedulerAction::RefreshTokenOnce
        );
        assert!(matches!(
            sched.handle_signal(RateLimitSignal::Unauthorized401),
            SchedulerAction::AbortPermanent(TransferError::Unauthorized)
        ));

        // After a successful request, refresh allowance resets.
        sched.on_success();
        assert_eq!(
            sched.handle_signal(RateLimitSignal::Unauthorized401),
            SchedulerAction::RefreshTokenOnce
        );
    }

    #[test]
    fn stops_immediately_on_403_and_preserves_unknown_quota_reset() {
        let mut sched = RateLimitScheduler::new(RateLimitConfig::default());
        assert!(matches!(
            sched.handle_signal(RateLimitSignal::Forbidden403 {
                reason: "revoked".into()
            }),
            SchedulerAction::AbortPermanent(TransferError::Forbidden(_))
        ));

        let quota = sched.handle_signal(RateLimitSignal::QuotaExhausted {
            reset_at: None,
            message: "daily quota exceeded".into(),
        });
        assert_eq!(
            quota,
            SchedulerAction::PauseForQuota {
                reset_at: None,
                message: "daily quota exceeded".into(),
            }
        );
    }

    #[test]
    fn deterministic_exponential_backoff_is_bounded() {
        let cfg = RateLimitConfig {
            max_retries: 4,
            base_backoff_ms: 100,
            max_backoff_ms: 500,
            ..Default::default()
        };
        let mut s1 = RateLimitScheduler::new(cfg.clone());
        let mut s2 = RateLimitScheduler::new(cfg);

        for _ in 0..4 {
            let a1 = s1.handle_signal(RateLimitSignal::RateLimited429 {
                retry_after_secs: None,
            });
            let a2 = s2.handle_signal(RateLimitSignal::RateLimited429 {
                retry_after_secs: None,
            });
            assert_eq!(a1, a2);
            if let SchedulerAction::RetryAfter(d) = a1 {
                assert!(d <= Duration::from_millis(500));
            } else {
                panic!("expected RetryAfter");
            }
        }
        assert!(matches!(
            s1.handle_signal(RateLimitSignal::RateLimited429 {
                retry_after_secs: None
            }),
            SchedulerAction::AbortPermanent(TransferError::RateLimited { .. })
        ));
    }
}
