//! SoundCloud provider adapter (`ProviderId::SoundCloud`).
//!
//! # Compliance Gate (`ADR-006`)
//!
//! SoundCloud integration is **BLOCKED** pending official app registration, current API
//! endpoint/rate-limit verification, and explicit track entitlement verification.
//!
//! # Strict Preview Policy
//!
//! SoundCloud's declared playback backend is [`PlaybackBackend::Preview`]. A 30-second
//! preview (`PREVIEW_MAX_DURATION_MS = 30_000`) MUST NEVER be labeled, surfaced, or
//! played back as a full-length track. Full-track playback is only permissible if
//! SoundCloud explicitly grants stream entitlements for a specific track under a verified
//! app registration.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};
use url::Url;

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official SoundCloud REST API base URL (post-approval only).
pub const OFFICIAL_API_BASE_URL: &str = "https://api.soundcloud.com";

/// Official SoundCloud OAuth 2.1 authorization endpoint (PKCE).
pub const OFFICIAL_AUTH_URL: &str = "https://secure.soundcloud.com/authorize";

/// Official SoundCloud OAuth 2.1 token endpoint.
pub const OFFICIAL_TOKEN_URL: &str = "https://secure.soundcloud.com/oauth/token";

/// Official SoundCloud API guide documentation.
pub const OFFICIAL_API_DOCS_URL: &str = "https://developers.soundcloud.com/docs/api/guide";

/// Official SoundCloud API rate limits documentation.
pub const OFFICIAL_RATE_LIMITS_DOCS_URL: &str =
    "https://developers.soundcloud.com/docs/api/rate-limits";

/// Maximum duration of a SoundCloud preview stream in milliseconds (30 seconds).
///
/// Previews MUST NEVER be presented as full tracks in the UI or playback controller.
pub const PREVIEW_MAX_DURATION_MS: u64 = 30_000;

/// Architecture Decision Record governing SoundCloud integration.
pub const ADR_REF: &str = "docs/adr/ADR-006-soundcloud.md";

/// Human-readable reason explaining why SoundCloud is currently blocked.
pub const BLOCKED_REASON: &str = "SoundCloud is BLOCKED (ADR-006): pending official app \
    registration, endpoint/rate-limit testing, and track entitlement verification. Any 30-second \
    preview MUST remain strictly typed as PlaybackBackend::Preview and NEVER be labeled as a \
    full track.";

/// SoundCloud provider adapter (policy-gated until `ADR-006` release gate is satisfied).
#[derive(Clone, Debug)]
pub struct SoundCloudProvider {
    api_base_url: String,
}

impl SoundCloudProvider {
    /// Constructs the default policy-gated SoundCloud provider.
    pub fn new_default() -> Self {
        Self {
            api_base_url: OFFICIAL_API_BASE_URL.to_string(),
        }
    }

    /// Returns the configured official SoundCloud API base URL.
    pub fn api_base_url(&self) -> &str {
        &self.api_base_url
    }

    /// Validates an HTTPS preview URL and wraps it strictly as a capped 30-second
    /// [`PlaybackSource::PreviewStream`], ensuring previews are never misrepresented
    /// as full authorized streams.
    pub fn build_preview_source(preview_url: &str) -> Result<PlaybackSource, ProviderError> {
        let parsed = Url::parse(preview_url).map_err(|e| {
            ProviderError::InvalidInput(format!("invalid SoundCloud preview URL: {e}"))
        })?;
        if parsed.scheme() != "https" {
            return Err(ProviderError::InvalidInput(
                "SoundCloud preview URL must use https://".to_string(),
            ));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(ProviderError::InvalidInput(
                "SoundCloud preview URL must not embed credentials".to_string(),
            ));
        }
        Ok(PlaybackSource::PreviewStream {
            url: parsed.to_string(),
            max_duration_ms: PREVIEW_MAX_DURATION_MS,
        })
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for SoundCloudProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for SoundCloudProvider {
    fn id(&self) -> ProviderId {
        ProviderId::SoundCloud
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
            playback_backend: PlaybackBackend::Preview,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate {
            provider: ProviderId::SoundCloud,
            status: PolicyStatus::RequiresApproval,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "Requires registered SoundCloud OAuth application and verified track \
                    entitlements. Preview streams (30s) must always use PlaybackBackend::Preview \
                    and never be presented as full tracks."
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
    async fn soundcloud_enforces_preview_backend_and_adr006_gate() {
        let provider = SoundCloudProvider::new_default();
        assert_eq!(provider.id(), ProviderId::SoundCloud);
        assert_eq!(provider.api_base_url(), OFFICIAL_API_BASE_URL);

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::Preview);
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);
        assert!(!caps.background_playback);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::SoundCloud);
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

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("30-second"));
                assert!(reason.contains("Preview"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        assert!(matches!(
            provider.search("synth", PageRequest::default()).await,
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

        let track_ref = TrackRef::new(ProviderId::SoundCloud, AccountId::new("acct"), "sc-42");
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

    #[test]
    fn preview_helper_enforces_https_and_30s_cap() {
        let preview = SoundCloudProvider::build_preview_source(
            "https://cf-hls-media.sndcdn.com/preview/sample.mp3",
        )
        .expect("valid https preview URL");
        assert_eq!(
            preview,
            PlaybackSource::PreviewStream {
                url: "https://cf-hls-media.sndcdn.com/preview/sample.mp3".to_string(),
                max_duration_ms: 30_000,
            }
        );

        assert!(matches!(
            SoundCloudProvider::build_preview_source("http://example.com/preview.mp3"),
            Err(ProviderError::InvalidInput(_))
        ));
        assert!(matches!(
            SoundCloudProvider::build_preview_source("https://user:pass@example.com/preview.mp3"),
            Err(ProviderError::InvalidInput(_))
        ));
    }
}
