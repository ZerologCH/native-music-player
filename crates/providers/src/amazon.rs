//! Amazon Music provider adapter (`ProviderId::AmazonMusic`).
//!
//! # Compliance Gate (`ADR-009`)
//!
//! Amazon Music integration is **BLOCKED** pending Amazon Music Business Development
//! approval for official Web API v2 + Login with Amazon (LWA) access, authorized playback
//! integration clearance, and verification of device and subscription-tier limits in
//! Switzerland (`CH`). Zero confidential LWA secrets may be embedded in the desktop binary.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official Amazon Music Web API v2 overview documentation.
pub const OFFICIAL_API_DOCS_URL: &str =
    "https://developer.amazon.com/docs/music/API_web_overview_v2.html";

/// Official Amazon Music Login with Amazon (LWA) integration guide.
pub const OFFICIAL_LWA_DOCS_URL: &str = "https://developer.amazon.com/docs/music/API_web_LWA.html";

/// Official Login with Amazon (LWA) OAuth 2.0 authorization endpoint.
pub const OFFICIAL_LWA_AUTH_URL: &str = "https://www.amazon.com/ap/oa";

/// Official Login with Amazon (LWA) OAuth 2.0 token endpoint.
pub const OFFICIAL_LWA_TOKEN_URL: &str = "https://api.amazon.com/auth/o2/token";

/// Architecture Decision Record governing Amazon Music integration.
pub const ADR_REF: &str = "docs/adr/ADR-009-amazon-music.md";

/// Human-readable reason explaining why Amazon Music is currently blocked.
pub const BLOCKED_REASON: &str = "Amazon Music is BLOCKED (ADR-009): official Amazon Music \
    Web API v2 and Login with Amazon (LWA) playback integration require Amazon Business \
    Development approval, plus verified device and subscription-tier limits.";

/// Amazon Music provider adapter (policy-gated until `ADR-009` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct AmazonMusicProvider {
    lwa_auth_url: String,
    lwa_token_url: String,
}

impl AmazonMusicProvider {
    /// Constructs the default policy-gated Amazon Music provider.
    pub fn new_default() -> Self {
        Self {
            lwa_auth_url: OFFICIAL_LWA_AUTH_URL.to_string(),
            lwa_token_url: OFFICIAL_LWA_TOKEN_URL.to_string(),
        }
    }

    /// Returns the official Login with Amazon (LWA) authorization endpoint.
    pub fn lwa_auth_url(&self) -> &str {
        &self.lwa_auth_url
    }

    /// Returns the official Login with Amazon (LWA) token endpoint.
    pub fn lwa_token_url(&self) -> &str {
        &self.lwa_token_url
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for AmazonMusicProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for AmazonMusicProvider {
    fn id(&self) -> ProviderId {
        ProviderId::AmazonMusic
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
            playback_backend: PlaybackBackend::Unavailable,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate {
            provider: ProviderId::AmazonMusic,
            status: PolicyStatus::Blocked,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "Requires Amazon Music Business Development approval for Web API v2 + LWA \
                    and authorized playback; verify device and subscription-tier limits."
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
    async fn amazon_music_enforces_bd_approval_block_and_adr009_gate() {
        let provider = AmazonMusicProvider::new_default();
        assert_eq!(provider.id(), ProviderId::AmazonMusic);
        assert_eq!(provider.lwa_auth_url(), OFFICIAL_LWA_AUTH_URL);
        assert_eq!(provider.lwa_token_url(), OFFICIAL_LWA_TOKEN_URL);

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::Unavailable);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);
        assert!(!caps.background_playback);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::AmazonMusic);
        assert_eq!(gate.status, PolicyStatus::Blocked);
        assert_eq!(gate.adr_ref, ADR_REF);
        assert!(gate.is_blocked());
        assert!(!gate.allows_multi_service_search);
        assert!(!gate.allows_multi_service_queue);
        assert!(!gate.allows_audio_cache);
        assert!(!gate.allows_dsp_pipeline);
        assert!(gate.requires_attribution);
        assert!(gate.requires_written_approval);
        assert!(!MultiServicePolicy::can_combine_queue(&gate, &gate));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            PlaybackBackend::NativeAuthorized
        ));

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("Web API v2"));
                assert!(reason.contains("Business Development"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("rock", PageRequest::default()).await,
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

        let track_ref = TrackRef::new(ProviderId::AmazonMusic, AccountId::new("acct"), "amz-1");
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
