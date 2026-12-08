//! Offline item lifecycle state machine and entitlement playback authorization.
//!
//! Key security and compliance invariants:
//! - A completed download (`Verified`) is **never** equivalent to permission to play
//!   (`Playable`). Explicit entitlement authorization is mandatory.
//! - Legal state transitions are strictly enforced; `Downloading` cannot bypass
//!   `Verified`, `ApprovalRequired` cannot jump to `Queued`/`Downloading`, and `Revoked`
//!   can only transition to `Removed`.
//! - Clock-rollback detection rejects playback whenever `now_utc < last_verified_utc` (or
//!   `now_utc < issued_utc`), requiring an online entitlement refresh (`RefreshRequired`).
//! - No hard-coded 30-day assumption: non-local items without an explicit expiry timestamp
//!   fail closed (`RefreshRequired`).

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::OfflineError;

/// Canonical 13-state offline item lifecycle state machine.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfflineItemState {
    /// Offline downloads are not supported for this item or provider edition.
    NotSupported,
    /// Explicit written provider approval is required before this item can be downloaded.
    ApprovalRequired,
    /// Item is eligible for offline download under current capability and entitlement policy.
    Eligible,
    /// Item is waiting in the bounded download queue.
    Queued,
    /// Item is actively streaming encrypted chunks into a `.part` container.
    Downloading,
    /// Transfer is paused by user action, battery/Wi-Fi constraint, or backoff.
    Paused,
    /// Encrypted container integrity and authentication tags have been verified,
    /// but playback permission has NOT yet been authorized.
    Verified,
    /// Container is verified AND current entitlement authorizes offline playback.
    Playable,
    /// Online entitlement refresh is required (e.g., offline grace elapsed or clock rollback).
    RefreshRequired,
    /// Offline licence has expired; playback is denied until renewed.
    Expired,
    /// Provider or rights holder revoked offline access; playback is permanently denied
    /// and local encrypted content must be removed.
    Revoked,
    /// Download, verification, or storage operation failed; retry or removal required.
    Failed,
    /// Encrypted object has been deleted and removed from offline availability.
    Removed,
}

impl OfflineItemState {
    /// Returns all 13 canonical states in deterministic order.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::NotSupported,
            Self::ApprovalRequired,
            Self::Eligible,
            Self::Queued,
            Self::Downloading,
            Self::Paused,
            Self::Verified,
            Self::Playable,
            Self::RefreshRequired,
            Self::Expired,
            Self::Revoked,
            Self::Failed,
            Self::Removed,
        ]
    }

    /// Stable lowercase identifier suitable for UI projection, logs, and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotSupported => "not_supported",
            Self::ApprovalRequired => "approval_required",
            Self::Eligible => "eligible",
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Verified => "verified",
            Self::Playable => "playable",
            Self::RefreshRequired => "refresh_required",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::Failed => "failed",
            Self::Removed => "removed",
        }
    }

    /// Returns `true` if transitioning from `self` to `next` is permitted by the
    /// offline lifecycle state machine.
    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        use OfflineItemState::*;
        match (self, next) {
            // Terminal/blocked states
            (NotSupported, Removed) => true,
            (ApprovalRequired, Eligible | Removed) => true,

            // Pre-download & active transfer states
            (Eligible, Queued | ApprovalRequired | NotSupported | Revoked | Removed) => true,
            (Queued, Downloading | Paused | Failed | Revoked | Removed) => true,
            // Downloading MUST pass through Verified before Playable (never skip verification!)
            (Downloading, Paused | Verified | Failed | Revoked | Removed) => true,
            (Paused, Queued | Downloading | Failed | Revoked | Removed) => true,

            // Verified != Playable: explicit authorization transitions Verified -> Playable
            (Verified, Playable | RefreshRequired | Expired | Revoked | Failed | Removed) => true,
            (Playable, RefreshRequired | Expired | Revoked | Failed | Removed) => true,

            // Refresh & expiry recovery
            (RefreshRequired, Playable | Expired | Revoked | Failed | Removed) => true,
            (Expired, RefreshRequired | Playable | Queued | Revoked | Removed) => true,

            // Revoked is strictly one-way to Removed (never playable or downloadable again)
            (Revoked, Removed) => true,

            // Failure & removal recovery
            (Failed, Queued | Eligible | Revoked | Removed) => true,
            (Removed, Eligible) => true,

            _ => false,
        }
    }

    /// Validates a transition from `self` to `next`, returning a structured [`TransitionError`]
    /// if forbidden.
    pub fn validate_transition(self, next: Self) -> Result<(), TransitionError> {
        if self.can_transition_to(next) {
            return Ok(());
        }
        let reason = match (self, next) {
            (Self::Downloading, Self::Playable) => {
                "cannot skip Verified state; authenticated integrity check must complete before Playable"
            }
            (Self::ApprovalRequired, Self::Queued | Self::Downloading | Self::Playable) => {
                "provider approval is required before queuing, downloading, or playing"
            }
            (Self::Revoked, _) => {
                "revoked offline items may only transition to Removed"
            }
            (Self::NotSupported, _) => {
                "unsupported offline items may only transition to Removed"
            }
            (from, to) if from == to => "redundant self-transition is disallowed",
            _ => "transition violates offline lifecycle state machine",
        };
        Err(TransitionError {
            from: self,
            to: next,
            reason: reason.to_owned(),
        })
    }
}

impl fmt::Display for OfflineItemState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned when an illegal [`OfflineItemState`] transition is attempted.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("illegal transition from `{from}` to `{to}`: {reason}")]
pub struct TransitionError {
    /// Current state.
    pub from: OfflineItemState,
    /// Attempted target state.
    pub to: OfflineItemState,
    /// Explanation of the violated invariant.
    pub reason: String,
}

impl From<TransitionError> for OfflineError {
    fn from(err: TransitionError) -> Self {
        Self::InvalidStateTransition {
            from: err.from,
            to: err.to,
            reason: err.reason,
        }
    }
}

/// Recommended recovery or compliance action when playback is denied.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeniedAction {
    /// No user recovery action available (e.g., unsupported or already removed).
    None,
    /// Explicit written provider approval is required.
    RequestProviderApproval,
    /// Complete or re-run authenticated integrity verification.
    VerifyIntegrity,
    /// Run explicit entitlement authorization after verification (`Verified` -> `Playable`).
    AuthorizeEntitlement,
    /// Reconnect to verify/refresh entitlement (e.g., clock rollback or grace elapsed).
    RefreshOnline,
    /// Renew expired licence or subscription.
    RenewLicence,
    /// Remove revoked local content immediately.
    RemoveContent,
    /// Redownload corrupted or failed content via an authorized route.
    Redownload,
}

/// Outcome of evaluating whether an offline item may be played at `now_utc`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntitlementDecision {
    /// Playback is currently authorized.
    Allow {
        /// Optional UTC expiry timestamp for display or scheduled refresh.
        expires_utc: Option<i64>,
        /// Whether playback accounting must be reported to the provider when required.
        reporting_required: bool,
    },
    /// Playback is strictly denied.
    Deny {
        /// Effective state resulting from the evaluation (e.g., `RefreshRequired` on rollback).
        effective_state: OfflineItemState,
        /// Truthful explanation for denying playback.
        reason: String,
        /// Required user or system action to resolve the denial.
        action_required: DeniedAction,
    },
}

impl EntitlementDecision {
    /// Returns `true` if and only if playback is allowed.
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allow { .. })
    }
}

/// Per-item entitlement and lifecycle state used to authorize offline playback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementRecord {
    /// Canonical provider identifier.
    pub provider: String,
    /// Account identifier (hashed when persisted to disk).
    pub account_id: String,
    /// Item identifier within the provider catalog.
    pub item_id: String,
    /// Current lifecycle state.
    pub state: OfflineItemState,
    /// UTC epoch seconds when the entitlement was issued.
    pub issued_utc: i64,
    /// UTC epoch seconds when the entitlement was last verified online/authoritatively.
    pub last_verified_utc: i64,
    /// Hard UTC expiry timestamp in epoch seconds.
    ///
    /// Never assumes a hard-coded 30-day interval; for non-local-owned items, `None`
    /// fails closed and denies playback until an authoritative expiry is provided.
    pub expires_utc: Option<i64>,
    /// Optional offline check-in deadline before hard expiry.
    pub offline_grace_until_utc: Option<i64>,
    /// `true` strictly for user-owned local files (never commercial provider media).
    pub is_local_user_owned: bool,
    /// `true` only after authenticated AES-256-GCM verification of every vault chunk.
    pub integrity_verified: bool,
    /// Sticky revocation flag; overrides all other signals.
    pub revoked: bool,
    /// Whether authorized offline playback must be recorded for provider reporting.
    pub reporting_required: bool,
}

impl EntitlementRecord {
    /// Performs a validated state transition, updating `self.state` only on success.
    pub fn transition_to(&mut self, next: OfflineItemState) -> Result<(), TransitionError> {
        self.state.validate_transition(next)?;
        self.state = next;
        if next == OfflineItemState::Revoked {
            self.revoked = true;
        }
        Ok(())
    }

    /// Evaluates whether this item is currently permitted to play at `now_utc`.
    ///
    /// Enforces:
    /// 1. Revoked, ApprovalRequired, NotSupported, Removed, Failed -> always Deny.
    /// 2. `Verified` alone is NOT equivalent to `Playable` -> Deny (`AuthorizeEntitlement`).
    /// 3. Integrity verification flag must be `true`.
    /// 4. Clock rollback (`now_utc < last_verified_utc` or `now_utc < issued_utc`) ->
    ///    Deny with `effective_state = RefreshRequired`.
    /// 5. Non-local items require an explicit `expires_utc`; expiry -> Deny (`Expired`).
    /// 6. Offline grace window expiry -> Deny (`RefreshRequired`).
    #[must_use]
    pub fn can_play_now(&self, now_utc: i64) -> EntitlementDecision {
        if self.revoked || self.state == OfflineItemState::Revoked {
            return EntitlementDecision::Deny {
                effective_state: OfflineItemState::Revoked,
                reason: "Offline entitlement has been revoked; content must be removed."
                    .to_owned(),
                action_required: DeniedAction::RemoveContent,
            };
        }

        match self.state {
            OfflineItemState::ApprovalRequired => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::ApprovalRequired,
                    reason: "Provider approval required before offline playback.".to_owned(),
                    action_required: DeniedAction::RequestProviderApproval,
                };
            }
            OfflineItemState::NotSupported => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::NotSupported,
                    reason: "Offline playback is not supported for this item.".to_owned(),
                    action_required: DeniedAction::None,
                };
            }
            OfflineItemState::Removed => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Removed,
                    reason: "Offline content has been removed.".to_owned(),
                    action_required: DeniedAction::None,
                };
            }
            OfflineItemState::Failed => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Failed,
                    reason: "Offline item is in Failed state; redownload or removal required."
                        .to_owned(),
                    action_required: DeniedAction::Redownload,
                };
            }
            OfflineItemState::Verified => {
                // Critical invariant: Verified/Downloaded alone is NOT Playable!
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Verified,
                    reason: "Downloaded and verified content is not yet authorized for playback; explicit entitlement authorization is required."
                        .to_owned(),
                    action_required: DeniedAction::AuthorizeEntitlement,
                };
            }
            OfflineItemState::Eligible
            | OfflineItemState::Queued
            | OfflineItemState::Downloading
            | OfflineItemState::Paused => {
                return EntitlementDecision::Deny {
                    effective_state: self.state,
                    reason: format!(
                        "Offline item is `{}` and not ready for playback.",
                        self.state
                    ),
                    action_required: DeniedAction::VerifyIntegrity,
                };
            }
            OfflineItemState::RefreshRequired => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::RefreshRequired,
                    reason: "Online entitlement refresh is required before playback.".to_owned(),
                    action_required: DeniedAction::RefreshOnline,
                };
            }
            OfflineItemState::Expired => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Expired,
                    reason: "Offline entitlement has expired; renewal required.".to_owned(),
                    action_required: DeniedAction::RenewLicence,
                };
            }
            OfflineItemState::Revoked => {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Revoked,
                    reason: "Offline entitlement has been revoked.".to_owned(),
                    action_required: DeniedAction::RemoveContent,
                };
            }
            OfflineItemState::Playable => {}
        }

        if !self.integrity_verified {
            return EntitlementDecision::Deny {
                effective_state: OfflineItemState::Failed,
                reason: "Authenticated vault integrity verification has not passed.".to_owned(),
                action_required: DeniedAction::Redownload,
            };
        }

        // Clock-rollback detection: deny immediately if wall clock moved behind last verification
        // or issuance timestamp!
        if now_utc < self.last_verified_utc || now_utc < self.issued_utc {
            return EntitlementDecision::Deny {
                effective_state: OfflineItemState::RefreshRequired,
                reason: format!(
                    "Clock rollback detected (observed {now_utc} < last_verified {}); online entitlement refresh required.",
                    self.last_verified_utc.max(self.issued_utc)
                ),
                action_required: DeniedAction::RefreshOnline,
            };
        }

        // Expiry check (non-local items MUST have an explicit authoritative expiry timestamp).
        if !self.is_local_user_owned {
            let Some(expires_utc) = self.expires_utc else {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::RefreshRequired,
                    reason: "Missing authoritative licence expiry timestamp; failing closed."
                        .to_owned(),
                    action_required: DeniedAction::RefreshOnline,
                };
            };

            if now_utc >= expires_utc {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Expired,
                    reason: format!(
                        "Offline entitlement expired at UTC {expires_utc} (observed {now_utc})."
                    ),
                    action_required: DeniedAction::RenewLicence,
                };
            }

            if let Some(grace_until) = self.offline_grace_until_utc {
                if now_utc >= grace_until {
                    return EntitlementDecision::Deny {
                        effective_state: OfflineItemState::RefreshRequired,
                        reason: format!(
                            "Offline grace period ended at UTC {grace_until}; online refresh required."
                        ),
                        action_required: DeniedAction::RefreshOnline,
                    };
                }
            }
        } else if let Some(expires_utc) = self.expires_utc {
            if now_utc >= expires_utc {
                return EntitlementDecision::Deny {
                    effective_state: OfflineItemState::Expired,
                    reason: format!(
                        "Local fixture entitlement expired at UTC {expires_utc} (observed {now_utc})."
                    ),
                    action_required: DeniedAction::RenewLicence,
                };
            }
        }

        EntitlementDecision::Allow {
            expires_utc: self.expires_utc,
            reporting_required: self.reporting_required,
        }
    }

    /// Evaluates [`Self::can_play_now`] and transitions `self.state` when clock rollback,
    /// expiry, grace timeout, or revocation invalidates a previously `Playable` record.
    pub fn evaluate_and_update(&mut self, now_utc: i64) -> EntitlementDecision {
        let decision = self.can_play_now(now_utc);
        if let EntitlementDecision::Deny {
            effective_state, ..
        } = &decision
        {
            if *effective_state != self.state && self.state.can_transition_to(*effective_state) {
                self.state = *effective_state;
            }
        }
        decision
    }
}
