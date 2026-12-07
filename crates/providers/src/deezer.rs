//! Deezer provider adapter (`ProviderId::Deezer`).
//!
//! # Compliance Gate (`ADR-007`)
//!
//! Deezer integration is **BLOCKED**: new third-party developer app registrations are
//! currently closed per Deezer Community Manager confirmation. Integration requires an
//! explicit Deezer partner agreement before authentication, metadata access, or playback
//! may be enabled. Full-track streaming MUST NOT be promised or simulated.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official Deezer public API base URL (reference only; app registrations closed).
pub const OFFICIAL_API_BASE_URL: &str = "https://api.deezer.com";

/// Official Deezer developer portal documentation.
pub const OFFICIAL_DEVELOPER_DOCS_URL: &str = "https://developers.deezer.com/";

/// Official Deezer Community Manager statement confirming closed app registrations.
pub const COMMUNITY_STATUS_URL: &str = "https://en.deezercommunity.com/features-feedback-44/\
    request-for-permission-to-use-the-deezer-api-for-a-commercial-web-application-83619\
    ?postid=269448";

/// Architecture Decision Record governing Deezer integration.
pub const ADR_REF: &str = "docs/adr/ADR-007-deezer.md";

/// Human-readable reason explaining why Deezer is currently blocked.
pub const BLOCKED_REASON: &str = "Deezer is BLOCKED (ADR-007): new third-party developer app \
    registrations are currently closed per Deezer Community Manager confirmation. Partner \
    access must be requested and approved in writing; full streaming cannot be promised.";

/// Deezer provider adapter (policy-gated until `ADR-007` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct DeezerProvider {
    api_base_url: String,
}

impl DeezerProvider {
    /// Constructs the default policy-gated Deezer provider.
    pub fn new_default() -> Self {
        Self {
            api_base_url: OFFICIAL_API_BASE_URL.to_string(),
        }
    }

    /// Returns the official Deezer API base URL constant.
    pub fn api_base_url(&self) -> &str {
        &self.api_base_url
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for DeezerProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for DeezerProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Deezer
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
            provider: ProviderId::Deezer,
            status: PolicyStatus::Blocked,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "New Deezer developer app registrations are closed per Community Manager. \
                    Blocked pending written partner agreement; do not promise full streaming."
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
    async fn deezer_enforces_closed_registration_block_and_adr007_gate() {
        let provider = DeezerProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Deezer);
        assert_eq!(provider.api_base_url(), OFFICIAL_API_BASE_URL);

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::Unavailable);
        assert!(!caps.search);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::Deezer);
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
        assert!(!MultiServicePolicy::can_combine_search(&[&gate]));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            PlaybackBackend::NativeAuthorized
        ));

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("closed"));
                assert!(reason.contains("Community Manager"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("jazz", PageRequest::default()).await,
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

        let track_ref = TrackRef::new(ProviderId::Deezer, AccountId::new("acct"), "dz-1");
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
