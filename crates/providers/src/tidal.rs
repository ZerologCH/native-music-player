//! TIDAL provider adapter (`ProviderId::Tidal`).
//!
//! # Compliance Gate (`ADR-005`)
//!
//! TIDAL integration is **BLOCKED** pending:
//! 1. Official TIDAL Developer app registration and written API/SDK approval.
//! 2. Verified TIDAL SDK Player integration — the TIDAL SDK Player is the **only**
//!    permitted third-party audio playback path. Direct audio stream extraction,
//!    unofficial decryption, or routing SDK audio through a custom DSP pipeline is
//!    strictly forbidden.
//! 3. Verified Windows 11 x64 host compatibility and Swiss (`CH`) subscriber testing.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official TIDAL OpenAPI v2 base URL (metadata & catalog, post-approval only).
pub const OFFICIAL_API_BASE_URL: &str = "https://openapi.tidal.com/v2";

/// Official TIDAL OAuth 2.0 authorization endpoint (PKCE).
pub const OFFICIAL_AUTH_URL: &str = "https://login.tidal.com/authorize";

/// Official TIDAL OAuth 2.0 token endpoint.
pub const OFFICIAL_TOKEN_URL: &str = "https://auth.tidal.com/v1/oauth2/token";

/// Official TIDAL API & SDK overview documentation.
pub const OFFICIAL_SDK_DOCS_URL: &str =
    "https://developer.tidal.com/documentation/api-sdk/api-sdk-overview";

/// Architecture Decision Record governing TIDAL integration.
pub const ADR_REF: &str = "docs/adr/ADR-005-tidal.md";

/// Human-readable reason explaining why TIDAL is currently blocked.
pub const BLOCKED_REASON: &str = "TIDAL is BLOCKED (ADR-005): the official TIDAL SDK Player is \
    the only allowed third-party playback path. Requires official TIDAL Developer approval, \
    verified Windows host compatibility, and authorized subscription testing before enablement.";

/// TIDAL provider adapter (policy-gated until `ADR-005` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct TidalProvider {
    api_base_url: String,
    country_code: String,
}

impl TidalProvider {
    /// Constructs the default policy-gated TIDAL provider.
    pub fn new_default() -> Self {
        Self {
            api_base_url: OFFICIAL_API_BASE_URL.to_string(),
            country_code: "CH".to_string(),
        }
    }

    /// Returns the configured official TIDAL API base URL.
    pub fn api_base_url(&self) -> &str {
        &self.api_base_url
    }

    /// Returns the default region code (`CH` — Switzerland test region).
    pub fn country_code(&self) -> &str {
        &self.country_code
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for TidalProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for TidalProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Tidal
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
            provider: ProviderId::Tidal,
            status: PolicyStatus::RequiresApproval,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "OfficialSdk only: TIDAL SDK Player is the sole permitted third-party \
                    playback path. Zero raw stream extraction, offline audio caching, or custom \
                    DSP routing permitted."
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
    async fn tidal_enforces_official_sdk_player_and_adr005_gate() {
        let provider = TidalProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Tidal);
        assert_eq!(provider.api_base_url(), OFFICIAL_API_BASE_URL);
        assert_eq!(provider.country_code(), "CH");

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::OfficialSdk);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);
        assert!(!caps.background_playback);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::Tidal);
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

        let local_gate = PolicyGate::default_for(ProviderId::Local);
        assert!(!MultiServicePolicy::can_combine_queue(&local_gate, &gate));
        assert!(!MultiServicePolicy::can_combine_search(&[
            &local_gate,
            &gate
        ]));

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("TIDAL SDK Player"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("ambient", PageRequest::default()).await,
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

        let track_ref = TrackRef::new(ProviderId::Tidal, AccountId::new("acct"), "tidal-1");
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
