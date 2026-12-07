//! Apple Music provider adapter (`ProviderId::AppleMusic`).
//!
//! # Compliance Gate (`ADR-004`)
//!
//! Apple Music integration is **BLOCKED** pending:
//! 1. Verified Apple Developer Program registration and MusicKit entitlements.
//! 2. Explicit architectural escalation for Apple Media Services Private Key handling
//!    (private keys MUST NEVER be embedded in this MIT-licensed desktop binary; a
//!    server-side developer-token signer conflicts with the No-Cloud architecture rule
//!    and requires explicit client sign-off).
//! 3. Verified MusicKit JS isolated playback host on Windows (separate process/origin,
//!    strict IPC allowlist; main GUI stays Rust/egui/wgpu) or native MusicKit bridge on
//!    Apple platforms, plus active subscriber Music User Token verification in region `CH`.
//!
//! Zero DRM bypass, zero stream extraction, and zero embedded Apple private keys.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official Apple Music REST API v1 base URL (metadata & catalog, post-approval only).
pub const OFFICIAL_API_BASE_URL: &str = "https://api.music.apple.com/v1";

/// Official Apple MusicKit overview documentation.
pub const OFFICIAL_MUSICKIT_DOCS_URL: &str = "https://developer.apple.com/musickit/";

/// Official Apple Music API reference documentation.
pub const OFFICIAL_API_DOCS_URL: &str = "https://developer.apple.com/documentation/applemusicapi";

/// Official Apple Developer Program License Agreement.
pub const OFFICIAL_LICENSE_AGREEMENT_URL: &str =
    "https://developer.apple.com/support/terms/apple-developer-program-license-agreement/";

/// Architecture Decision Record governing Apple Music integration.
pub const ADR_REF: &str = "docs/adr/ADR-004-apple-music.md";

/// Human-readable reason explaining why Apple Music is currently blocked.
pub const BLOCKED_REASON: &str = "Apple Music is BLOCKED (ADR-004): requires Apple Developer \
    Program registration, active user MusicKit token/subscription, verified isolated MusicKit JS \
    playback host on Windows (or native MusicKit bridge on Apple platforms), and explicit client \
    escalation on Apple Media Services private key signing vs. No-Cloud policy. No private keys \
    may be embedded in the desktop binary.";

/// Apple Music provider adapter (policy-gated until `ADR-004` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct AppleMusicProvider {
    api_base_url: String,
    storefront: String,
}

impl AppleMusicProvider {
    /// Constructs the default policy-gated Apple Music provider.
    pub fn new_default() -> Self {
        Self {
            api_base_url: OFFICIAL_API_BASE_URL.to_string(),
            storefront: "ch".to_string(),
        }
    }

    /// Returns the configured official Apple Music API base URL.
    pub fn api_base_url(&self) -> &str {
        &self.api_base_url
    }

    /// Returns the default storefront region (`ch` — Switzerland test region).
    pub fn storefront(&self) -> &str {
        &self.storefront
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for AppleMusicProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for AppleMusicProvider {
    fn id(&self) -> ProviderId {
        ProviderId::AppleMusic
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: false,
            library: false,
            playlists: false,
            likes: false,
            playlist_mutations: false,
            seek: false,
            background_playback: false,
            quality_selection: false,
            offline_cache: false,
            dsp_allowed: false,
            playback_backend: PlaybackBackend::OfficialSdk,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate {
            provider: ProviderId::AppleMusic,
            status: PolicyStatus::RequiresApproval,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "OfficialSdk only (MusicKit JS isolated host on Windows / native MusicKit \
                    bridge on Apple platforms). Never embed Apple Media Services private keys; \
                    escalate developer-token signing conflict against No-Cloud policy."
                .to_string(),
        }
    }

    fn account_status(&self) -> AccountStatus {
        AccountStatus::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }

    async fn search(
        &self,
        _query: &str,
        _page: PageRequest,
    ) -> Result<SearchResult, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn library_tracks(&self, _page: PageRequest) -> Result<Page<Track>, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn playlists(&self, _page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn resolve_playback(&self, _track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        Ok(PlaybackSource::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use nmp_core::{AccountId, MultiServicePolicy};

    use super::*;

    #[tokio::test]
    async fn apple_music_enforces_official_sdk_and_adr004_gate() {
        let provider = AppleMusicProvider::new_default();
        assert_eq!(provider.id(), ProviderId::AppleMusic);
        assert_eq!(provider.api_base_url(), OFFICIAL_API_BASE_URL);
        assert_eq!(provider.storefront(), "ch");

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::OfficialSdk);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);
        assert!(!caps.background_playback);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::AppleMusic);
        assert_eq!(gate.status, PolicyStatus::RequiresApproval);
        assert_eq!(gate.adr_ref, ADR_REF);
        assert!(!gate.allows_multi_service_search);
        assert!(!gate.allows_multi_service_queue);
        assert!(!gate.allows_audio_cache);
        assert!(!gate.allows_dsp_pipeline);
        assert!(gate.requires_attribution);
        assert!(gate.requires_written_approval);
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            caps.playback_backend
        ));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            PlaybackBackend::NativeAuthorized
        ));

        let local_gate = PolicyGate::default_for(ProviderId::Local);
        assert!(!MultiServicePolicy::can_combine_queue(&local_gate, &gate));
        assert!(!MultiServicePolicy::can_combine_search(&[
            &local_gate,
            &gate
        ]));

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("MusicKit JS"));
                assert!(reason.contains("private key"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("test", PageRequest::default()).await,
            Err(ProviderError::Blocked { ref adr_ref, .. }) if adr_ref == ADR_REF
        ));
        assert!(matches!(
            provider.library_tracks(PageRequest::default()).await,
            Err(ProviderError::Blocked { ref adr_ref, .. }) if adr_ref == ADR_REF
        ));
        assert!(matches!(
            provider.playlists(PageRequest::default()).await,
            Err(ProviderError::Blocked { ref adr_ref, .. }) if adr_ref == ADR_REF
        ));

        let track_ref = TrackRef::new(ProviderId::AppleMusic, AccountId::new("acct"), "12345");
        let source = provider
            .resolve_playback(&track_ref)
            .await
            .expect("resolve_playback returns Blocked source");
        assert!(matches!(
            source,
            PlaybackSource::Blocked { ref adr_ref, .. } if adr_ref == ADR_REF
        ));
        assert!(provider.disconnect().await.is_ok());
    }
}
