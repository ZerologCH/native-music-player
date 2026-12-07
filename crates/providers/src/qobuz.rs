//! Qobuz provider adapter (`ProviderId::Qobuz`).
//!
//! # Compliance Gate (`ADR-008`)
//!
//! Qobuz integration is **BLOCKED** pending official partner access from Qobuz.
//! No public third-party streaming API endpoint is published; no reverse-engineered
//! endpoints, embedded app secrets, or unverified Hi-Res/lossless audio quality claims
//! are permitted prior to a signed Qobuz partner agreement.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official Qobuz partnerships & partner-access portal (no public streaming API exists).
pub const OFFICIAL_PARTNER_PORTAL_URL: &str =
    "https://www.qobuz.com/us-en/page/annonceurs-partenariats";

/// Architecture Decision Record governing Qobuz integration.
pub const ADR_REF: &str = "docs/adr/ADR-008-qobuz.md";

/// Human-readable reason explaining why Qobuz is currently blocked.
pub const BLOCKED_REASON: &str = "Qobuz is BLOCKED (ADR-008): official Qobuz partner access \
    is required before any authentication, metadata retrieval, playback, or audio quality / \
    usage rights may be confirmed. Zero unofficial endpoints or reverse-engineered secrets \
    permitted.";

/// Qobuz provider adapter (policy-gated until `ADR-008` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct QobuzProvider {
    partner_portal_url: String,
}

impl QobuzProvider {
    /// Constructs the default policy-gated Qobuz provider.
    pub fn new_default() -> Self {
        Self {
            partner_portal_url: OFFICIAL_PARTNER_PORTAL_URL.to_string(),
        }
    }

    /// Returns the official Qobuz partner portal URL.
    pub fn partner_portal_url(&self) -> &str {
        &self.partner_portal_url
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for QobuzProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for QobuzProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Qobuz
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
            provider: ProviderId::Qobuz,
            status: PolicyStatus::Blocked,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "Partner access required via official Qobuz partnerships portal. Do not \
                    confirm Hi-Res/FLAC audio quality or usage rights prior to signed agreement."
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
    async fn qobuz_enforces_partner_access_block_and_adr008_gate() {
        let provider = QobuzProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Qobuz);
        assert_eq!(provider.partner_portal_url(), OFFICIAL_PARTNER_PORTAL_URL);

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::Unavailable);
        assert!(!caps.quality_selection);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::Qobuz);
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
                assert!(reason.contains("partner access"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("classical", PageRequest::default()).await,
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

        let track_ref = TrackRef::new(ProviderId::Qobuz, AccountId::new("acct"), "qb-1");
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
