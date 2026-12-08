//! Provider-independent [`OfflineProvider`] trait, deterministic [`SyntheticFixtureProvider`],
//! and compile-time-isolated commercial provider adapter stubs (strictly fail-closed).
//!
//! # Security & Compliance Rules
//! - [`SyntheticFixtureProvider`] strictly rejects any commercial provider identifier
//!   (`spotify`, `youtube`, `youtube-music`, `ytmusic`, etc.) so test fixture authorities can
//!   never be reached from production provider routes.
//! - Commercial adapter stubs ([`SpotifyApprovedOfflineAdapter`] and
//!   [`YouTubeApprovedPartnerAdapter`]) compile ONLY under their isolated edition features,
//!   contain zero endpoint URLs, zero HTTP clients, zero DRM bypasses, and unconditionally
//!   fail closed with [`OfflineError::ProviderApprovalRequired`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use async_trait::async_trait;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::capability::{
    normalize_provider_id, CapabilityEvaluation, CapabilityPolicy, CapabilityRequest,
    OfflineCapability, ProviderScope,
};
#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
use crate::capability::SPOTIFY_OFFLINE_POLICY_REF;
#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
use crate::capability::YOUTUBE_OFFLINE_POLICY_REF;
use crate::error::OfflineError;
use crate::vault::MAX_CHUNK_SIZE;

/// Entitlement grant returned by an [`OfflineProvider`] upon initial eligibility check or renewal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementGrant {
    /// Catalog item identifier.
    pub item_id: String,
    /// UTC epoch seconds when this grant was issued.
    pub issued_utc: i64,
    /// Authoritative UTC expiry timestamp (`None` permitted strictly for local user-owned media).
    pub expires_utc: Option<i64>,
    /// Optional offline grace check-in timestamp before hard expiry.
    pub offline_grace_until_utc: Option<i64>,
    /// `true` strictly for user-owned local files or local synthetic fixtures.
    pub is_local_user_owned: bool,
    /// Whether the provider supports resuming interrupted byte streams.
    pub supports_resume: bool,
    /// Whether offline playback accounting must be reported to the provider.
    pub reporting_required: bool,
    /// Estimated total plaintext size in bytes for pre-write storage budget checks.
    pub estimated_size_bytes: u64,
}

/// Offline playback report submitted to an [`OfflineProvider`] when required by approved terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflinePlayReport {
    /// Canonical provider identifier.
    pub provider: String,
    /// Non-reversible account scope fingerprint (never raw PII in reports).
    pub account_scope_hash: String,
    /// Played item identifier.
    pub item_id: String,
    /// UTC epoch seconds when playback occurred.
    pub played_at_utc: i64,
    /// Duration played in seconds.
    pub duration_secs: u64,
}

/// Result of submitting an [`OfflinePlayReport`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayReportOutcome {
    /// Provider does not require offline playback accounting for this item.
    NotRequired,
    /// Playback event was recorded by the provider authority.
    Recorded,
    /// Playback event was queued locally for deferred reporting when online.
    DeferredOffline,
}

/// Result of invoking provider revocation cleanup.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevocationOutcome {
    /// Local encrypted state cleaned up with zero network calls.
    RevokedLocally,
    /// Local state cleaned up and provider authority acknowledged revocation.
    RevokedWithProviderAck,
}

/// Bounded streaming chunk source yielding chunks of at most [`MAX_CHUNK_SIZE`] (64 KiB) bytes.
#[async_trait]
pub trait ChunkSource: Send {
    /// Yields the next plaintext chunk (`<= MAX_CHUNK_SIZE`), `None` on clean EOF,
    /// or `Some(Err(...))` on transient/rate-limit/fatal stream failure.
    async fn next_chunk(&mut self) -> Option<Result<Vec<u8>, OfflineError>>;
}

/// Boxed bounded streaming chunk source returned by [`OfflineProvider::fetch_stream_chunks`].
pub struct ChunkStream {
    inner: Box<dyn ChunkSource>,
    total_size_hint: Option<u64>,
}

impl ChunkStream {
    /// Wraps a [`ChunkSource`] with an optional total size hint in bytes.
    #[must_use]
    pub fn new(inner: Box<dyn ChunkSource>, total_size_hint: Option<u64>) -> Self {
        Self {
            inner,
            total_size_hint,
        }
    }

    /// Optional total stream size hint in bytes.
    #[must_use]
    pub const fn total_size_hint(&self) -> Option<u64> {
        self.total_size_hint
    }

    /// Pulls the next bounded chunk (`<= MAX_CHUNK_SIZE`).
    pub async fn next_chunk(&mut self) -> Option<Result<Vec<u8>, OfflineError>> {
        match self.inner.next_chunk().await {
            Some(Ok(chunk)) if chunk.len() > MAX_CHUNK_SIZE => {
                Some(Err(OfflineError::ChunkSizeExceeded {
                    size: chunk.len(),
                    max_size: MAX_CHUNK_SIZE,
                }))
            }
            other => other,
        }
    }
}

/// Provider-independent offline lifecycle and content-delivery interface.
#[async_trait]
pub trait OfflineProvider: Send + Sync {
    /// Canonical provider identifier.
    fn provider_id(&self) -> &str;

    /// Returns `true` strictly for deterministic synthetic test fixtures.
    fn is_synthetic_fixture(&self) -> bool {
        false
    }

    /// Evaluates offline capability against the fail-closed [`CapabilityPolicy`].
    fn capability(
        &self,
        policy: &CapabilityPolicy,
        req: &CapabilityRequest,
    ) -> CapabilityEvaluation;

    /// Checks whether `(account_id, item_id)` is currently entitled for offline download.
    async fn check_entitlement(
        &self,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError>;

    /// Opens a bounded streaming chunk source (`<= 64 KiB` chunks) for `(account_id, item_id)`.
    async fn fetch_stream_chunks(
        &self,
        account_id: &str,
        item_id: &str,
        resume_from_byte: u64,
    ) -> Result<ChunkStream, OfflineError>;

    /// Refreshes an existing offline entitlement with the provider authority.
    async fn refresh_entitlement(
        &self,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError>;

    /// Executes provider-side cleanup on revocation or removal.
    async fn revoke_and_cleanup(
        &self,
        account_id: &str,
        item_id: &str,
    ) -> Result<RevocationOutcome, OfflineError>;

    /// Reports an authorized offline play event when required by approved provider terms.
    async fn report_offline_play_if_required(
        &self,
        report: &OfflinePlayReport,
    ) -> Result<PlayReportOutcome, OfflineError>;
}

/// Specification of a deterministic synthetic fixture audio track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntheticTrackSpec {
    /// Fixture item identifier.
    pub item_id: String,
    /// Total generated synthetic audio length in bytes.
    pub total_bytes: u64,
    /// Chunk size emitted by the fixture stream (`1..=MAX_CHUNK_SIZE`).
    pub chunk_size: usize,
    /// Deterministic seed used to generate reproducible synthetic PCM-like audio bytes.
    pub audio_seed: u64,
    /// Licence duration in seconds from issuance / renewal.
    pub licence_ttl_secs: i64,
    /// Optional offline grace duration in seconds (`< licence_ttl_secs`).
    pub offline_grace_secs: Option<i64>,
    /// Whether this fixture item simulates required offline play reporting.
    pub reporting_required: bool,
    /// Whether this fixture item simulates provider resume support.
    pub supports_resume: bool,
}

impl SyntheticTrackSpec {
    /// Creates a standard 256 KiB synthetic fixture track with a 7-day test licence TTL.
    #[must_use]
    pub fn standard(item_id: impl Into<String>, total_bytes: u64, audio_seed: u64) -> Self {
        Self {
            item_id: item_id.into(),
            total_bytes,
            chunk_size: 32 * 1024,
            audio_seed,
            licence_ttl_secs: 7 * 24 * 3600,
            offline_grace_secs: None,
            reporting_required: false,
            supports_resume: true,
        }
    }
}

#[derive(Clone, Debug)]
struct SyntheticTrackState {
    spec: SyntheticTrackSpec,
    revoked: bool,
    subscription_lapsed: bool,
    remaining_rate_limits: u32,
    rate_limit_retry_after_secs: u64,
    remaining_transient_failures: u32,
    fail_stream_at_chunk: Option<usize>,
}

/// Deterministic local synthetic fixture [`OfflineProvider`] for testing, benchmarking, and
/// offline pipeline verification.
///
/// # Hard Isolation Guarantee
/// - Always reports [`Self::is_synthetic_fixture`] `== true`.
/// - Strictly rejects commercial provider IDs (`spotify`, `youtube`, `youtube-music`,
///   `ytmusic`, `apple`, `tidal`, `deezer`, `amazon`, `qobuz`, `soundcloud`, etc.) at
///   construction time AND during capability evaluation.
pub struct SyntheticFixtureProvider {
    provider_id: String,
    clock_utc: AtomicI64,
    tracks: Mutex<HashMap<String, SyntheticTrackState>>,
    play_reports: Mutex<Vec<OfflinePlayReport>>,
    revocation_cleanups: Mutex<Vec<(String, String)>>,
}

impl SyntheticFixtureProvider {
    /// Compile-time marker proving this type is strictly a synthetic fixture authority.
    pub const IS_SYNTHETIC_FIXTURE: bool = true;

    /// Creates a new [`SyntheticFixtureProvider`] with a strictly validated synthetic ID.
    ///
    /// Rejects any commercial provider ID (`spotify`, `youtube`, etc.) and any ID that does
    /// not start with `"synthetic-"`.
    pub fn new(provider_id: impl Into<String>, initial_now_utc: i64) -> Result<Self, OfflineError> {
        let id = provider_id.into();
        let cleaned = id.trim().to_ascii_lowercase();
        let scope = normalize_provider_id(&cleaned);
        let forbidden_fragments = [
            "spotify",
            "youtube",
            "ytmusic",
            "apple",
            "tidal",
            "deezer",
            "amazon",
            "qobuz",
            "soundcloud",
        ];
        if scope != ProviderScope::SyntheticFixture
            || forbidden_fragments.iter().any(|f| cleaned.contains(f))
        {
            return Err(OfflineError::SyntheticFixtureProviderRejected { provider: id });
        }

        Ok(Self {
            provider_id: cleaned,
            clock_utc: AtomicI64::new(initial_now_utc),
            tracks: Mutex::new(HashMap::new()),
            play_reports: Mutex::new(Vec::new()),
            revocation_cleanups: Mutex::new(Vec::new()),
        })
    }

    /// Returns the deterministic test clock value in UTC epoch seconds.
    #[must_use]
    pub fn now_utc(&self) -> i64 {
        self.clock_utc.load(Ordering::SeqCst)
    }

    /// Sets the deterministic test clock to `now_utc`.
    pub fn set_clock_utc(&self, now_utc: i64) {
        self.clock_utc.store(now_utc, Ordering::SeqCst);
    }

    /// Advances (or rolls back if negative) the deterministic test clock by `delta_secs`.
    pub fn advance_clock_secs(&self, delta_secs: i64) -> i64 {
        self.clock_utc.fetch_add(delta_secs, Ordering::SeqCst) + delta_secs
    }

    /// Registers a deterministic synthetic track fixture.
    pub fn register_track(&self, spec: SyntheticTrackSpec) {
        let mut tracks = self.tracks.lock();
        tracks.insert(
            spec.item_id.clone(),
            SyntheticTrackState {
                spec,
                revoked: false,
                subscription_lapsed: false,
                remaining_rate_limits: 0,
                rate_limit_retry_after_secs: 0,
                remaining_transient_failures: 0,
                fail_stream_at_chunk: None,
            },
        );
    }

    /// Simulates provider rights revocation for `item_id`.
    pub fn set_revoked(&self, item_id: &str, revoked: bool) {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.revoked = revoked;
        }
    }

    /// Simulates subscription lapse / rights withdrawal for `item_id`.
    pub fn set_subscription_lapsed(&self, item_id: &str, lapsed: bool) {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.subscription_lapsed = lapsed;
        }
    }

    /// Programs the next `attempts` fetch calls for `item_id` to fail with
    /// [`OfflineError::RateLimited`] honoring `retry_after_secs`.
    pub fn inject_rate_limit(&self, item_id: &str, attempts: u32, retry_after_secs: u64) {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.remaining_rate_limits = attempts;
            track.rate_limit_retry_after_secs = retry_after_secs;
        }
    }

    /// Programs the next `attempts` fetch calls for `item_id` to fail transiently.
    pub fn inject_transient_failures(&self, item_id: &str, attempts: u32) {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.remaining_transient_failures = attempts;
        }
    }

    /// Programs stream fetch for `item_id` to abort mid-stream at `chunk_index` once.
    pub fn inject_mid_stream_failure(&self, item_id: &str, chunk_index: Option<usize>) {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.fail_stream_at_chunk = chunk_index;
        }
    }

    /// Computes the exact expected synthetic plaintext bytes for a registered fixture track
    /// (for test verification only; streaming delivery never allocates the whole track at once).
    #[must_use]
    pub fn expected_synthetic_bytes(&self, item_id: &str) -> Option<Vec<u8>> {
        let tracks = self.tracks.lock();
        let state = tracks.get(item_id)?;
        let mut out = Vec::with_capacity(state.spec.total_bytes as usize);
        let chunk_sz = state.spec.chunk_size.clamp(1, MAX_CHUNK_SIZE);
        let mut offset = 0u64;
        let mut chunk_idx = 0u64;
        while offset < state.spec.total_bytes {
            let len = ((state.spec.total_bytes - offset) as usize).min(chunk_sz);
            out.extend_from_slice(&generate_synthetic_chunk(
                state.spec.audio_seed,
                chunk_idx,
                len,
            ));
            offset += len as u64;
            chunk_idx += 1;
        }
        Some(out)
    }

    /// Returns a snapshot of recorded offline playback reports.
    #[must_use]
    pub fn recorded_play_reports(&self) -> Vec<OfflinePlayReport> {
        self.play_reports.lock().clone()
    }

    /// Returns a snapshot of `(account_id, item_id)` revocation cleanup calls.
    #[must_use]
    pub fn revocation_cleanups(&self) -> Vec<(String, String)> {
        self.revocation_cleanups.lock().clone()
    }
}

struct SyntheticChunkGenerator {
    seed: u64,
    total_bytes: u64,
    chunk_size: usize,
    offset: u64,
    chunk_index: usize,
    fail_at_chunk: Option<usize>,
}

#[async_trait]
impl ChunkSource for SyntheticChunkGenerator {
    async fn next_chunk(&mut self) -> Option<Result<Vec<u8>, OfflineError>> {
        if self.offset >= self.total_bytes {
            return None;
        }
        if self.fail_at_chunk == Some(self.chunk_index) {
            self.fail_at_chunk = None;
            return Some(Err(OfflineError::Transient {
                message: format!(
                    "simulated mid-stream interruption at chunk {}",
                    self.chunk_index
                ),
            }));
        }
        let len = ((self.total_bytes - self.offset) as usize).min(self.chunk_size);
        let bytes = generate_synthetic_chunk(self.seed, self.chunk_index as u64, len);
        self.offset += len as u64;
        self.chunk_index += 1;
        Some(Ok(bytes))
    }
}

/// Deterministically generates `len` synthetic PCM-like audio fixture bytes in bounded memory.
fn generate_synthetic_chunk(seed: u64, chunk_index: u64, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut block = 0u64;
    while out.len() < len {
        let mut h = Sha256::new();
        h.update(b"zerolog-synthetic-audio-v1:");
        h.update(seed.to_le_bytes());
        h.update(chunk_index.to_le_bytes());
        h.update(block.to_le_bytes());
        let digest = h.finalize();
        let need = (len - out.len()).min(digest.len());
        out.extend_from_slice(&digest[..need]);
        block += 1;
    }
    out
}

#[async_trait]
impl OfflineProvider for SyntheticFixtureProvider {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }

    fn is_synthetic_fixture(&self) -> bool {
        true
    }

    fn capability(
        &self,
        policy: &CapabilityPolicy,
        req: &CapabilityRequest,
    ) -> CapabilityEvaluation {
        // Hard isolation: synthetic fixture provider NEVER evaluates or authorizes commercial
        // provider identifiers even if accidentally called with one.
        if normalize_provider_id(&req.provider) != ProviderScope::SyntheticFixture {
            return CapabilityEvaluation {
                capability: OfflineCapability::Unsupported,
                permitted: false,
                reason: "SyntheticFixtureProvider rejects non-synthetic commercial provider requests."
                    .to_owned(),
                policy_ref: "Owner Directive Section 6 (Synthetic Fixture Isolation)".to_owned(),
                matched_approval_id: None,
                ignored_untrusted_overrides: Vec::new(),
            };
        }
        policy.evaluate(req)
    }

    async fn check_entitlement(
        &self,
        _account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        let tracks = self.tracks.lock();
        let state = tracks.get(item_id).ok_or_else(|| OfflineError::NotFound {
            item_id: item_id.to_owned(),
        })?;
        if state.revoked {
            return Err(OfflineError::EntitlementDenied {
                item_id: item_id.to_owned(),
                state: crate::OfflineItemState::Revoked,
                reason: "synthetic fixture item has been revoked".to_owned(),
            });
        }
        if state.subscription_lapsed {
            return Err(OfflineError::EntitlementDenied {
                item_id: item_id.to_owned(),
                state: crate::OfflineItemState::Expired,
                reason: "synthetic fixture subscription lapsed".to_owned(),
            });
        }

        let expires_utc = Some(now_utc.saturating_add(state.spec.licence_ttl_secs));
        let offline_grace_until_utc = state
            .spec
            .offline_grace_secs
            .map(|g| now_utc.saturating_add(g));

        Ok(EntitlementGrant {
            item_id: item_id.to_owned(),
            issued_utc: now_utc,
            expires_utc,
            offline_grace_until_utc,
            is_local_user_owned: false,
            supports_resume: state.spec.supports_resume,
            reporting_required: state.spec.reporting_required,
            estimated_size_bytes: state.spec.total_bytes,
        })
    }

    async fn fetch_stream_chunks(
        &self,
        _account_id: &str,
        item_id: &str,
        _resume_from_byte: u64,
    ) -> Result<ChunkStream, OfflineError> {
        let mut tracks = self.tracks.lock();
        let state = tracks.get_mut(item_id).ok_or_else(|| OfflineError::NotFound {
            item_id: item_id.to_owned(),
        })?;

        if state.revoked {
            return Err(OfflineError::EntitlementDenied {
                item_id: item_id.to_owned(),
                state: crate::OfflineItemState::Revoked,
                reason: "synthetic fixture item revoked before transfer".to_owned(),
            });
        }
        if state.remaining_rate_limits > 0 {
            state.remaining_rate_limits -= 1;
            return Err(OfflineError::RateLimited {
                retry_after_secs: state.rate_limit_retry_after_secs,
            });
        }
        if state.remaining_transient_failures > 0 {
            state.remaining_transient_failures -= 1;
            return Err(OfflineError::Transient {
                message: "simulated transient fixture fetch failure".to_owned(),
            });
        }

        let fail_at_chunk = state.fail_stream_at_chunk.take();
        let chunk_size = state.spec.chunk_size.clamp(1, MAX_CHUNK_SIZE);
        let gen = SyntheticChunkGenerator {
            seed: state.spec.audio_seed,
            total_bytes: state.spec.total_bytes,
            chunk_size,
            offset: 0,
            chunk_index: 0,
            fail_at_chunk,
        };
        Ok(ChunkStream::new(Box::new(gen), Some(state.spec.total_bytes)))
    }

    async fn refresh_entitlement(
        &self,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        self.check_entitlement(account_id, item_id, now_utc).await
    }

    async fn revoke_and_cleanup(
        &self,
        account_id: &str,
        item_id: &str,
    ) -> Result<RevocationOutcome, OfflineError> {
        if let Some(track) = self.tracks.lock().get_mut(item_id) {
            track.revoked = true;
        }
        self.revocation_cleanups
            .lock()
            .push((account_id.to_owned(), item_id.to_owned()));
        Ok(RevocationOutcome::RevokedWithProviderAck)
    }

    async fn report_offline_play_if_required(
        &self,
        report: &OfflinePlayReport,
    ) -> Result<PlayReportOutcome, OfflineError> {
        let required = self
            .tracks
            .lock()
            .get(&report.item_id)
            .is_some_and(|t| t.spec.reporting_required);
        if !required {
            return Ok(PlayReportOutcome::NotRequired);
        }
        self.play_reports.lock().push(report.clone());
        Ok(PlayReportOutcome::Recorded)
    }
}

/// Fail-closed Spotify offline adapter stub compiled ONLY under `edition-spotify-proposal`
/// or `edition-multi-gated`.
///
/// Contains ZERO endpoint URLs, ZERO HTTP clients, ZERO audio extraction, and ZERO DRM
/// circumvention. Always returns [`OfflineCapability::ApprovalRequired`] and
/// [`OfflineError::ProviderApprovalRequired`] until explicit written Spotify authorisation
/// and an approved SDK/delivery interface are integrated and independently audited.
#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
#[derive(Clone, Debug, Default)]
pub struct SpotifyApprovedOfflineAdapter;

#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
impl SpotifyApprovedOfflineAdapter {
    /// Creates the strictly fail-closed Spotify offline adapter stub.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn approval_error(action: &str) -> OfflineError {
        OfflineError::ProviderApprovalRequired {
            provider: "spotify".to_owned(),
            reason: format!(
                "Cannot execute `{action}`: Spotify written product/SDK/offline approval is required. \
                 Developer Terms IV.3.2 do not grant an independent public desktop download API; \
                 no audio extraction or unofficial caching is implemented."
            ),
            policy_ref: SPOTIFY_OFFLINE_POLICY_REF.to_owned(),
        }
    }
}

#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
#[async_trait]
impl OfflineProvider for SpotifyApprovedOfflineAdapter {
    fn provider_id(&self) -> &str {
        "spotify"
    }

    fn capability(
        &self,
        _policy: &CapabilityPolicy,
        _req: &CapabilityRequest,
    ) -> CapabilityEvaluation {
        // Strict fail-closed stub: no approved delivery interface is compiled yet,
        // so capability ALWAYS evaluates to ApprovalRequired regardless of runtime flags.
        CapabilityEvaluation {
            capability: OfflineCapability::ApprovalRequired,
            permitted: false,
            reason: "Spotify offline downloads are blocked pending explicit written Spotify authorisation of a supported product, SDK, DRM, and playback interface."
                .to_owned(),
            policy_ref: SPOTIFY_OFFLINE_POLICY_REF.to_owned(),
            matched_approval_id: None,
            ignored_untrusted_overrides: Vec::new(),
        }
    }

    async fn check_entitlement(
        &self,
        _account_id: &str,
        _item_id: &str,
        _now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        Err(Self::approval_error("check_entitlement"))
    }

    async fn fetch_stream_chunks(
        &self,
        _account_id: &str,
        _item_id: &str,
        _resume_from_byte: u64,
    ) -> Result<ChunkStream, OfflineError> {
        Err(Self::approval_error("fetch_stream_chunks"))
    }

    async fn refresh_entitlement(
        &self,
        _account_id: &str,
        _item_id: &str,
        _now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        Err(Self::approval_error("refresh_entitlement"))
    }

    async fn revoke_and_cleanup(
        &self,
        _account_id: &str,
        _item_id: &str,
    ) -> Result<RevocationOutcome, OfflineError> {
        // Local cleanup is always safe and makes zero network requests.
        Ok(RevocationOutcome::RevokedLocally)
    }

    async fn report_offline_play_if_required(
        &self,
        _report: &OfflinePlayReport,
    ) -> Result<PlayReportOutcome, OfflineError> {
        Err(Self::approval_error("report_offline_play_if_required"))
    }
}

/// Fail-closed YouTube Music offline adapter stub compiled ONLY under
/// `edition-youtube-proposal` or `edition-multi-gated`.
///
/// Explicitly enforces YouTube API Developer Policy III.E.1: BOTH storage AND offline
/// playback written partner exception are required (storage/caching approval alone is
/// insufficient, and YouTube Premium membership does not grant third-party offline rights).
/// Contains ZERO endpoint URLs, ZERO HTTP clients, and ZERO media access.
#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
#[derive(Clone, Debug, Default)]
pub struct YouTubeApprovedPartnerAdapter;

#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
impl YouTubeApprovedPartnerAdapter {
    /// Creates the strictly fail-closed YouTube Music partner adapter stub.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn approval_error(action: &str) -> OfflineError {
        OfflineError::ProviderApprovalRequired {
            provider: "youtube-music".to_owned(),
            reason: format!(
                "Cannot execute `{action}`: YouTube API Developer Policy III.E.1 requires explicit \
                 written partner approval covering BOTH storage AND offline playback (caching \
                 approval alone is insufficient, and YouTube Premium does not grant third-party \
                 offline rights)."
            ),
            policy_ref: YOUTUBE_OFFLINE_POLICY_REF.to_owned(),
        }
    }
}

#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
#[async_trait]
impl OfflineProvider for YouTubeApprovedPartnerAdapter {
    fn provider_id(&self) -> &str {
        "youtube-music"
    }

    fn capability(
        &self,
        _policy: &CapabilityPolicy,
        _req: &CapabilityRequest,
    ) -> CapabilityEvaluation {
        // Strict fail-closed stub: no approved partner interface is compiled yet.
        CapabilityEvaluation {
            capability: OfflineCapability::ApprovalRequired,
            permitted: false,
            reason: "YouTube Music offline downloads are blocked pending explicit Google/YouTube partner approval covering BOTH storage AND offline playback under YouTube API Developer Policy III.E.1."
                .to_owned(),
            policy_ref: YOUTUBE_OFFLINE_POLICY_REF.to_owned(),
            matched_approval_id: None,
            ignored_untrusted_overrides: Vec::new(),
        }
    }

    async fn check_entitlement(
        &self,
        _account_id: &str,
        _item_id: &str,
        _now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        Err(Self::approval_error("check_entitlement"))
    }

    async fn fetch_stream_chunks(
        &self,
        _account_id: &str,
        _item_id: &str,
        _resume_from_byte: u64,
    ) -> Result<ChunkStream, OfflineError> {
        Err(Self::approval_error("fetch_stream_chunks"))
    }

    async fn refresh_entitlement(
        &self,
        _account_id: &str,
        _item_id: &str,
        _now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        Err(Self::approval_error("refresh_entitlement"))
    }

    async fn revoke_and_cleanup(
        &self,
        _account_id: &str,
        _item_id: &str,
    ) -> Result<RevocationOutcome, OfflineError> {
        // Local cleanup is always safe and makes zero network requests.
        Ok(RevocationOutcome::RevokedLocally)
    }

    async fn report_offline_play_if_required(
        &self,
        _report: &OfflinePlayReport,
    ) -> Result<PlayReportOutcome, OfflineError> {
        Err(Self::approval_error("report_offline_play_if_required"))
    }
}
