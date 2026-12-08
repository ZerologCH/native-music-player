//! Provider-independent offline capability model and fail-closed approval policy.
//!
//! Enforces ZeroLog Music's governance and provider compliance invariants:
//! - Fail closed on ANY ambiguity, missing documentary evidence, expired approval,
//!   edition mismatch, or missing owner sign-off.
//! - Environment variables, config overrides, developer flags, or user-supplied API keys
//!   can **never** activate an unapproved commercial provider route.
//! - YouTube Music requires explicit partner exception covering **both** storage AND
//!   offline playback under YouTube API Developer Policy III.E.1 (storage/caching approval
//!   alone is insufficient).
//! - Spotify requires explicit written confirmation of permitted product, delivery
//!   interface, DRM, and offline playback implementation under Spotify Developer Terms IV.3.2.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ActiveEdition;

/// Policy reference for Spotify Developer Terms governing Conditional Downloads.
pub const SPOTIFY_OFFLINE_POLICY_REF: &str = "Spotify Developer Terms IV.3.2 & Policy";

/// Policy reference for YouTube API Developer Policy governing offline storage & playback.
pub const YOUTUBE_OFFLINE_POLICY_REF: &str =
    "YouTube API Developer Policies III.E.1 (storage + offline playback exception required)";

/// Canonical offline capability classification for a provider route.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfflineCapability {
    /// Local user-owned files or owner-authorised local synthetic test fixtures only.
    LocalOnly,
    /// Offline caching and playback delegated to a provider-owned/managed official client or SDK
    /// (e.g., official mobile App Remote SDK where explicitly approved and supported).
    ProviderManagedOffline,
    /// Explicit written partner offline integration approved for a specific product, OS, SDK,
    /// territory, DRM, storage, reporting, and revocation specification.
    PartnerOfflineApproved,
    /// Explicit written provider approval is required before any offline route may activate.
    ApprovalRequired,
    /// Offline downloads are unsupported for this provider or disallowed in the compiled edition.
    Unsupported,
    /// Previously recorded authorisation has been revoked; offline access must remain blocked.
    Revoked,
}

impl OfflineCapability {
    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalOnly => "local_only",
            Self::ProviderManagedOffline => "provider_managed_offline",
            Self::PartnerOfflineApproved => "partner_offline_approved",
            Self::ApprovalRequired => "approval_required",
            Self::Unsupported => "unsupported",
            Self::Revoked => "revoked",
        }
    }

    /// Returns `true` only if this capability authorizes initiating an offline download
    /// workflow (either local/fixture, provider-managed, or explicitly approved partner).
    #[must_use]
    pub const fn allows_offline_download(self) -> bool {
        matches!(
            self,
            Self::LocalOnly | Self::ProviderManagedOffline | Self::PartnerOfflineApproved
        )
    }

    /// Returns `true` if the ZeroLog local encrypted vault may store bytes for this route.
    ///
    /// Note: [`Self::ProviderManagedOffline`] delegates storage to the provider's official
    /// component and must NOT intercept protected audio into the ZeroLog vault.
    #[must_use]
    pub const fn allows_local_vault_storage(self) -> bool {
        matches!(self, Self::LocalOnly | Self::PartnerOfflineApproved)
    }

    /// Returns a truthful, non-misleading user-facing explanation string.
    #[must_use]
    pub const fn user_explanation(self) -> &'static str {
        match self {
            Self::LocalOnly => "Local and synthetic fixture offline storage is available.",
            Self::ProviderManagedOffline => {
                "Offline playback is managed by the authorised provider application or SDK."
            }
            Self::PartnerOfflineApproved => {
                "Authorised partner offline playback is active under recorded written terms."
            }
            Self::ApprovalRequired => {
                "Provider approval required — offline downloads are not available for this service in this edition."
            }
            Self::Unsupported => "Offline downloads are not supported for this service in this edition.",
            Self::Revoked => "Offline authorisation for this service has been revoked and disabled.",
        }
    }
}

/// Canonical normalized provider scope classification.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderScope {
    /// User-owned local media files.
    LocalOwned,
    /// Owner-authorised local synthetic fixture provider (strictly non-commercial).
    SyntheticFixture,
    /// Spotify commercial streaming service.
    Spotify,
    /// YouTube / YouTube Music commercial streaming service.
    YouTubeMusic,
    /// Any other external/commercial provider (always fails closed by default).
    Other(String),
}

impl ProviderScope {
    /// Canonical lowercase identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::LocalOwned => "local",
            Self::SyntheticFixture => "synthetic-fixture",
            Self::Spotify => "spotify",
            Self::YouTubeMusic => "youtube-music",
            Self::Other(id) => id.as_str(),
        }
    }

    /// Returns `true` if this scope represents a commercial/external provider requiring
    /// explicit written authorisation and edition checks.
    #[must_use]
    pub const fn is_commercial_or_external(&self) -> bool {
        !matches!(self, Self::LocalOwned | Self::SyntheticFixture)
    }
}

/// Normalizes an untrusted provider identifier string into a canonical [`ProviderScope`].
///
/// Catches aliases, casing variations, whitespace, and substrings so commercial services
/// (`spotify`, `youtube`, `ytmusic`, etc.) can never masquerade as local or synthetic scopes.
#[must_use]
pub fn normalize_provider_id(raw: &str) -> ProviderScope {
    let cleaned = raw.trim().to_ascii_lowercase();
    if cleaned.is_empty() {
        return ProviderScope::Other(String::new());
    }
    if cleaned == "local" || cleaned == "local-owned" || cleaned == "local_owned" {
        return ProviderScope::LocalOwned;
    }
    if cleaned.contains("spotify") || cleaned == "sp" {
        return ProviderScope::Spotify;
    }
    if cleaned.contains("youtube") || cleaned.contains("ytmusic") || cleaned == "yt" || cleaned == "ytm" {
        return ProviderScope::YouTubeMusic;
    }
    if cleaned == "synthetic-fixture" || cleaned.starts_with("synthetic-") {
        return ProviderScope::SyntheticFixture;
    }
    ProviderScope::Other(cleaned)
}

/// Approval lifecycle status of a documentary [`ApprovalEvidence`] record.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApprovalStatus {
    /// Outreach sent or pending response; NOT approval.
    Pending,
    /// Explicitly blocked or declined.
    Blocked,
    /// Explicit written authorisation executed and verified by owner review.
    ApprovedWritten,
    /// Previously granted authorisation has been revoked.
    Revoked,
    /// Previously granted authorisation has expired.
    Expired,
}

/// Granular rights scope documented in an [`ApprovalEvidence`] record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RightsScope {
    /// Written permission to store encrypted/protected media locally on-device.
    pub storage_permitted: bool,
    /// Written permission to play back stored media while offline.
    pub offline_playback_permitted: bool,
    /// Whether audio-only / background playback rights are explicitly included.
    pub audio_only_background_permitted: bool,
    /// Whether provider-mandated DRM / device binding is required.
    pub device_bound_drm_required: bool,
    /// Optional provider-mandated device limit (`None` if unspecified).
    pub max_devices: Option<u32>,
    /// Additional documented scope restrictions or conditions.
    pub notes: String,
}

/// Documentary approval evidence required to authorize any commercial provider offline route.
///
/// A feature flag, environment variable, or email acknowledgement is NEVER sufficient
/// evidence: every mandatory field must be non-empty, `status` must be
/// [`ApprovalStatus::ApprovedWritten`], and `owner_signoff` must be `true`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalEvidence {
    /// Unique approval registry entry identifier (e.g., `"OFF-SP-2026-001"`).
    pub approval_id: String,
    /// Provider identifier (normalized via [`normalize_provider_id`]).
    pub provider: String,
    /// Authorised ZeroLog product name/edition target (e.g., `"ZeroLog Music S"`).
    pub product: String,
    /// Target operating system (e.g., `"linux"`, `"windows"`, `"android"`, `"ios"`).
    pub os: String,
    /// Authorised provider SDK or partner API version string.
    pub sdk_version: String,
    /// Authorised geographic territory scope (e.g., `"CH,EU"` or `"global"`).
    pub territory: String,
    /// Detailed granted rights scope.
    pub rights_scope: RightsScope,
    /// Documented licence issuance, grace period, and renewal lifecycle specification.
    pub licence_lifecycle: String,
    /// Documented storage, encryption, and device-binding policy.
    pub storage_policy: String,
    /// Documented offline playback accounting / reporting policy.
    pub reporting_policy: String,
    /// Documented revocation, logout, and content-removal policy.
    pub revocation_policy: String,
    /// Current approval status.
    pub status: ApprovalStatus,
    /// Resulting capability granted when valid (`ProviderManagedOffline` or `PartnerOfflineApproved`).
    pub approved_capability: OfflineCapability,
    /// Immutable reference to archived written authorisation (NOT an email receipt or ticket).
    pub written_authorization_ref: String,
    /// Explicit owner review and activation sign-off.
    pub owner_signoff: bool,
    /// Edition identifier matching [`ActiveEdition::as_str`].
    pub edition: String,
    /// Optional UTC expiry timestamp (epoch seconds) of the written agreement.
    pub expires_utc: Option<i64>,
}

impl ApprovalEvidence {
    /// Verifies that every mandatory documentary field is populated and non-whitespace.
    #[must_use]
    pub fn has_complete_documentary_fields(&self) -> bool {
        let required = [
            self.approval_id.as_str(),
            self.provider.as_str(),
            self.product.as_str(),
            self.os.as_str(),
            self.sdk_version.as_str(),
            self.territory.as_str(),
            self.licence_lifecycle.as_str(),
            self.storage_policy.as_str(),
            self.reporting_policy.as_str(),
            self.revocation_policy.as_str(),
            self.written_authorization_ref.as_str(),
            self.edition.as_str(),
        ];
        required.iter().all(|field| !field.trim().is_empty())
    }
}

/// Request context passed to [`CapabilityPolicy::evaluate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRequest {
    /// Requested provider identifier.
    pub provider: String,
    /// Requesting product identifier.
    pub product: String,
    /// Current operating system identifier (e.g. `"linux"`, `"windows"`, `"android"`).
    pub os: String,
    /// Current territory code (e.g. `"CH"`).
    pub territory: String,
    /// Compiled edition of the running binary.
    pub active_edition: ActiveEdition,
    /// Current UTC timestamp in epoch seconds.
    pub now_utc: i64,
}

/// Untrusted runtime hints (environment variables, config overrides, developer flags, or
/// user-supplied API keys) passed solely to prove they are ignored for commercial routes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UntrustedCapabilityHints {
    /// Arbitrary environment variables observed at runtime.
    pub env_vars: BTreeMap<String, String>,
    /// Arbitrary config override flags.
    pub config_overrides: BTreeMap<String, String>,
    /// Whether a developer/debug override flag was set.
    pub dev_flag_enabled: bool,
    /// Whether a user-supplied API key or Premium subscription flag was supplied.
    pub user_api_key_present: bool,
    /// Whether the user claims an active commercial Premium subscription.
    pub claims_premium_subscription: bool,
}

/// Deterministic result of evaluating offline capability policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityEvaluation {
    /// Resulting capability classification.
    pub capability: OfflineCapability,
    /// Whether offline download workflow is permitted for this request.
    pub permitted: bool,
    /// Truthful explanation of the decision.
    pub reason: String,
    /// Governance or provider policy reference governing this decision.
    pub policy_ref: String,
    /// Matched `approval_id` if and only if an approved documentary record authorized it.
    pub matched_approval_id: Option<String>,
    /// Any untrusted hints that were explicitly ignored during evaluation.
    pub ignored_untrusted_overrides: Vec<String>,
}

/// Fail-closed offline capability policy evaluator.
///
/// By default contains zero commercial approvals (`CapabilityPolicy::default()`), causing
/// every commercial provider route to fail closed with [`OfflineCapability::ApprovalRequired`]
/// or [`OfflineCapability::Unsupported`].
#[derive(Clone, Debug, Default)]
pub struct CapabilityPolicy {
    records: Vec<ApprovalEvidence>,
}

impl CapabilityPolicy {
    /// Creates an empty fail-closed policy with zero commercial approvals.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a policy populated with documentary [`ApprovalEvidence`] records.
    #[must_use]
    pub fn with_records(records: Vec<ApprovalEvidence>) -> Self {
        Self { records }
    }

    /// Appends a documentary [`ApprovalEvidence`] record to the policy registry.
    pub fn add_record(&mut self, record: ApprovalEvidence) {
        self.records.push(record);
    }

    /// Returns a slice of registered approval evidence records.
    #[must_use]
    pub fn records(&self) -> &[ApprovalEvidence] {
        &self.records
    }

    /// Evaluates offline capability for `req`, failing closed on any missing evidence,
    /// ambiguity, expiration, edition mismatch, or unapproved scope.
    #[must_use]
    pub fn evaluate(&self, req: &CapabilityRequest) -> CapabilityEvaluation {
        let scope = normalize_provider_id(&req.provider);
        match scope {
            ProviderScope::LocalOwned => CapabilityEvaluation {
                capability: OfflineCapability::LocalOnly,
                permitted: true,
                reason: "User-owned local media permitted without commercial provider approval."
                    .to_owned(),
                policy_ref: "ZeroLog Core Local-First Policy".to_owned(),
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            },
            ProviderScope::SyntheticFixture => CapabilityEvaluation {
                capability: OfflineCapability::LocalOnly,
                permitted: true,
                reason: "Owner-authorised local synthetic fixture provider permitted for local testing only."
                    .to_owned(),
                policy_ref: "Owner Directive Section 2 (Synthetic Fixtures)".to_owned(),
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            },
            ProviderScope::Spotify | ProviderScope::YouTubeMusic | ProviderScope::Other(_) => {
                self.evaluate_commercial(&scope, req)
            }
        }
    }

    /// Evaluates offline capability while proving that untrusted environment variables,
    /// configuration overrides, developer flags, Premium labels, or user-supplied API keys
    /// can NEVER activate an unapproved commercial provider route.
    #[must_use]
    pub fn evaluate_with_untrusted_hints(
        &self,
        req: &CapabilityRequest,
        hints: &UntrustedCapabilityHints,
    ) -> CapabilityEvaluation {
        let mut ignored = Vec::new();
        for key in hints.env_vars.keys() {
            ignored.push(format!("env:{key}"));
        }
        for key in hints.config_overrides.keys() {
            ignored.push(format!("config:{key}"));
        }
        if hints.dev_flag_enabled {
            ignored.push("flag:dev_mode".to_owned());
        }
        if hints.user_api_key_present {
            ignored.push("credential:user_api_key".to_owned());
        }
        if hints.claims_premium_subscription {
            ignored.push("label:premium_subscription_claim".to_owned());
        }

        // Untrusted hints are strictly discarded; capability depends solely on verified
        // documentary evidence and compile-time edition isolation.
        let mut eval = self.evaluate(req);
        eval.ignored_untrusted_overrides = ignored;
        eval
    }

    fn evaluate_commercial(
        &self,
        scope: &ProviderScope,
        req: &CapabilityRequest,
    ) -> CapabilityEvaluation {
        let policy_ref = match scope {
            ProviderScope::Spotify => SPOTIFY_OFFLINE_POLICY_REF.to_owned(),
            ProviderScope::YouTubeMusic => YOUTUBE_OFFLINE_POLICY_REF.to_owned(),
            _ => "ZeroLog Default Fail-Closed Provider Policy".to_owned(),
        };

        // 1. Enforce compile-time edition isolation first.
        if !req.active_edition.permits_commercial_provider_stub(scope) {
            return CapabilityEvaluation {
                capability: OfflineCapability::Unsupported,
                permitted: false,
                reason: format!(
                    "Edition `{}` isolates and prohibits offline routes for provider `{}`.",
                    req.active_edition.as_str(),
                    scope.as_str()
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 2. Reject ambiguous or empty request scope fields.
        if req.product.trim().is_empty()
            || req.os.trim().is_empty()
            || req.territory.trim().is_empty()
        {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: "Missing product, OS, or territory in capability request; failing closed."
                    .to_owned(),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 3. Collect all records belonging to this normalized provider.
        let provider_records: Vec<&ApprovalEvidence> = self
            .records
            .iter()
            .filter(|rec| normalize_provider_id(&rec.provider) == *scope)
            .collect();

        if provider_records.is_empty() {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "No documentary written approval record exists for provider `{}`; failing closed.",
                    scope.as_str()
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 4. Revocation takes absolute precedence across any matching provider record.
        if let Some(revoked) = provider_records
            .iter()
            .find(|rec| rec.status == ApprovalStatus::Revoked || rec.approved_capability == OfflineCapability::Revoked)
        {
            return CapabilityEvaluation {
                capability: OfflineCapability::Revoked,
                permitted: false,
                reason: format!(
                    "Approval `{}` for provider `{}` is revoked; offline access blocked.",
                    revoked.approval_id,
                    scope.as_str()
                ),
                policy_ref,
                matched_approval_id: Some(revoked.approval_id.clone()),
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 5. Match exact scope: edition + product + os + territory.
        let matching: Vec<&ApprovalEvidence> = provider_records
            .into_iter()
            .filter(|rec| {
                rec.edition.eq_ignore_ascii_case(req.active_edition.as_str())
                    && rec.product.eq_ignore_ascii_case(&req.product)
                    && rec.os.eq_ignore_ascii_case(&req.os)
                    && territory_matches(&rec.territory, &req.territory)
            })
            .collect();

        if matching.is_empty() {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "No approval record matches edition `{}`, product `{}`, OS `{}`, territory `{}`; failing closed.",
                    req.active_edition.as_str(),
                    req.product,
                    req.os,
                    req.territory
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 6. Fail closed on ambiguity when multiple conflicting records match the same scope.
        if matching.len() > 1 {
            let first = matching[0];
            let has_conflict = matching.iter().skip(1).any(|other| {
                other.status != first.status
                    || other.approved_capability != first.approved_capability
                    || other.rights_scope != first.rights_scope
            });
            if has_conflict {
                return CapabilityEvaluation {
                    capability: OfflineCapability::ApprovalRequired,
                    permitted: false,
                    reason: format!(
                        "Ambiguous conflicting approval records ({}) matched provider `{}`; failing closed.",
                        matching.len(),
                        scope.as_str()
                    ),
                    policy_ref,
                    matched_approval_id: None,
                    ignored_untrusted_overrides: Vec::new(),
                };
            }
        }

        let record = matching[0];

        // 7. Validate documentary completeness, status, owner sign-off, expiry, and capability.
        if record.status != ApprovalStatus::ApprovedWritten {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "Approval `{}` has status `{:?}` rather than ApprovedWritten; failing closed.",
                    record.approval_id, record.status
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        if !record.owner_signoff {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "Approval `{}` lacks explicit owner sign-off after written terms review; failing closed.",
                    record.approval_id
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        if !record.has_complete_documentary_fields() {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "Approval `{}` is missing one or more mandatory documentary fields; failing closed.",
                    record.approval_id
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        if let Some(exp) = record.expires_utc {
            if req.now_utc >= exp {
                return CapabilityEvaluation {
                    capability: OfflineCapability::ApprovalRequired,
                    permitted: false,
                    reason: format!(
                        "Approval `{}` expired at UTC {exp}; failing closed.",
                        record.approval_id
                    ),
                    policy_ref,
                    matched_approval_id: None,
                    ignored_untrusted_overrides: Vec::new(),
                };
            }
        }

        if !matches!(
            record.approved_capability,
            OfflineCapability::ProviderManagedOffline | OfflineCapability::PartnerOfflineApproved
        ) {
            return CapabilityEvaluation {
                capability: OfflineCapability::ApprovalRequired,
                permitted: false,
                reason: format!(
                    "Approval `{}` does not grant a valid commercial offline capability (`{}`); failing closed.",
                    record.approval_id,
                    record.approved_capability.as_str()
                ),
                policy_ref,
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }

        // 8. Provider-specific mandatory rights scope gates.
        match scope {
            ProviderScope::YouTubeMusic => {
                if !(record.rights_scope.storage_permitted
                    && record.rights_scope.offline_playback_permitted)
                {
                    return CapabilityEvaluation {
                        capability: OfflineCapability::ApprovalRequired,
                        permitted: false,
                        reason: "YouTube API Developer Policies III.E.1 require explicit partner approval covering BOTH storage AND offline playback; storage-only or partial scope is insufficient."
                            .to_owned(),
                        policy_ref,
                        matched_approval_id: None,
                        ignored_untrusted_overrides: Vec::new(),
                    };
                }
            }
            ProviderScope::Spotify => {
                let valid_spotify_rights = match record.approved_capability {
                    OfflineCapability::ProviderManagedOffline => {
                        record.rights_scope.offline_playback_permitted
                    }
                    OfflineCapability::PartnerOfflineApproved => {
                        record.rights_scope.storage_permitted
                            && record.rights_scope.offline_playback_permitted
                    }
                    _ => false,
                };
                if !valid_spotify_rights {
                    return CapabilityEvaluation {
                        capability: OfflineCapability::ApprovalRequired,
                        permitted: false,
                        reason: "Spotify Developer Terms IV.3.2 require explicit written rights covering the delivery interface and offline playback."
                            .to_owned(),
                        policy_ref,
                        matched_approval_id: None,
                        ignored_untrusted_overrides: Vec::new(),
                    };
                }
            }
            _ => {
                if !(record.rights_scope.storage_permitted
                    && record.rights_scope.offline_playback_permitted)
                {
                    return CapabilityEvaluation {
                        capability: OfflineCapability::ApprovalRequired,
                        permitted: false,
                        reason: "Commercial provider offline approval requires both storage and offline playback rights."
                            .to_owned(),
                        policy_ref,
                        matched_approval_id: None,
                        ignored_untrusted_overrides: Vec::new(),
                    };
                }
            }
        }

        CapabilityEvaluation {
            capability: record.approved_capability,
            permitted: true,
            reason: format!(
                "Authorised by verified written approval `{}` (SDK `{}`).",
                record.approval_id, record.sdk_version
            ),
            policy_ref,
            matched_approval_id: Some(record.approval_id.clone()),
            ignored_untrusted_overrides: Vec::new(),
        }
    }
}

fn territory_matches(allowed_spec: &str, requested_territory: &str) -> bool {
    let req = requested_territory.trim();
    if req.is_empty() {
        return false;
    }
    if allowed_spec.trim().eq_ignore_ascii_case("global") {
        return true;
    }
    allowed_spec
        .split(',')
        .map(str::trim)
        .any(|code| !code.is_empty() && code.eq_ignore_ascii_case(req))
}
