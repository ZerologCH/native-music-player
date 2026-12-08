//! YouTube Music provider adapter (`ProviderId::YouTubeMusic`).
//!
//! # Compliance Gate (`ADR-002` — Official APIs / Visible IFrame / External Handoff Only)
//!
//! Native third-party YouTube Music audio stream extraction, audio/video separation,
//! DRM circumvention, ad blocking, offline audio caching, and hidden/background playback
//! are unconditionally **BLOCKED** under `ADR-002`:
//! 1. Google/YouTube does not provide an official public third-party YouTube Music
//!    raw audio streaming API.
//! 2. YouTube API Services Terms of Service and Developer Policies prohibit separating
//!    audio from video, extracting audio streams, circumventing DRM or access controls,
//!    blocking advertisements, caching/downloading audio for offline playback, and running
//!    hidden or background players.
//! 3. Only official YouTube Data API v3 metadata (when user-authorized via official OAuth),
//!    a visible official YouTube IFrame Player (`controls:1`, `>= 220x220 dp`, pauses when
//!    hidden/backgrounded), or honest external browser handoff to `https://music.youtube.com/`
//!    are permitted.

use async_trait::async_trait;
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};
use url::{Host, Url};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Canonical YouTube Music web URL permitted for external browser handoff.
pub const OFFICIAL_YOUTUBE_MUSIC_URL: &str = "https://music.youtube.com/";

/// Official YouTube API Services Developer Policies documentation URL.
pub const OFFICIAL_DEVELOPER_POLICIES_URL: &str =
    "https://developers.google.com/youtube/terms/developer-policies";

/// Official YouTube API Services Terms of Service URL.
pub const OFFICIAL_API_TOS_URL: &str =
    "https://developers.google.com/youtube/terms/api-services-terms-of-service";

/// Official YouTube Data API v3 documentation URL (metadata only; not a streaming API).
pub const OFFICIAL_DATA_API_DOCS_URL: &str = "https://developers.google.com/youtube/v3";

/// Official YouTube IFrame Player API script URL (visible embedded playback only).
pub const OFFICIAL_IFRAME_API_URL: &str = "https://www.youtube.com/iframe_api";

/// Architecture Decision Record governing YouTube Music integration.
pub const ADR_REF: &str = "docs/adr/ADR-002-youtube-music.md";

/// Human-readable policy error explaining why native YouTube Music audio streaming is blocked.
pub const BLOCKED_REASON: &str = "YouTube Music native audio stream extraction, offline audio \
    caching, and background playback are BLOCKED (ADR-002): Google/YouTube provides no official \
    public third-party YouTube Music audio streaming API, and YouTube API Services Terms of \
    Service strictly forbid stream extraction, audio/video separation, DRM circumvention, ad \
    blocking, and hidden/background players. Use the official YouTube Data API v3 + visible \
    official YouTube IFrame Player or external browser handoff to https://music.youtube.com/.";

/// Human-readable explanation attached to [`PlaybackSource::ExternalOnly`] handoffs.
pub const EXTERNAL_HANDOFF_REASON: &str =
    "YouTube Music native audio streaming is blocked (ADR-002); \
    opening https://music.youtube.com/ in your external browser or using the visible official \
    YouTube IFrame Player is required.";

/// Strictly validates that `raw` is an `https://` URL targeting `music.youtube.com`
/// with no embedded credentials or ASCII control characters.
pub fn validate_youtube_music_url(raw: &str) -> Result<Url, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ProviderError::InvalidInput(
            "YouTube Music external URL must be non-empty and free of control characters"
                .to_string(),
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|_| {
        ProviderError::InvalidInput(
            "YouTube Music external URL must be a valid https://music.youtube.com/ URL".to_string(),
        )
    })?;

    if parsed.scheme() != "https" {
        return Err(ProviderError::InvalidInput(
            "YouTube Music external URLs must strictly use https://".to_string(),
        ));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "YouTube Music external URLs must not contain embedded credentials".to_string(),
        ));
    }

    let is_yt_music = matches!(
        parsed.host(),
        Some(Host::Domain(domain))
            if domain.trim_end_matches('.').eq_ignore_ascii_case("music.youtube.com")
    );

    if !is_yt_music {
        return Err(ProviderError::InvalidInput(
            "YouTube Music external URL host must be music.youtube.com".to_string(),
        ));
    }

    Ok(parsed)
}

/// Validates a canonical 11-character YouTube video identifier (`[A-Za-z0-9_-]{11}`).
pub fn is_valid_youtube_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// YouTube Music provider adapter strictly enforcing `ADR-002` fail-closed defaults
/// with validated external handoff URL construction for `https://music.youtube.com/`.
#[derive(Clone, Debug)]
pub struct YouTubeMusicProvider {
    external_url: String,
}

impl YouTubeMusicProvider {
    /// Constructs the default policy-blocked [`YouTubeMusicProvider`].
    pub fn new_default() -> Self {
        Self {
            external_url: OFFICIAL_YOUTUBE_MUSIC_URL.to_string(),
        }
    }

    /// Returns the canonical YouTube Music external handoff URL (`https://music.youtube.com/`).
    pub fn external_url(&self) -> &str {
        &self.external_url
    }

    /// Returns an honest [`PlaybackSource::ExternalOnly`] handoff targeting
    /// `https://music.youtube.com/`.
    pub fn open_external(&self) -> PlaybackSource {
        PlaybackSource::ExternalOnly {
            url: self.external_url.clone(),
            reason: EXTERNAL_HANDOFF_REASON.to_string(),
        }
    }

    /// Builds an honest [`PlaybackSource::ExternalOnly`] handoff for an optional YouTube Music
    /// [`TrackRef`], defaulting to `https://music.youtube.com/`.
    ///
    /// Rejects non-YouTubeMusic provider references and any URL outside `https://music.youtube.com/`.
    pub fn open_external_for_track(
        &self,
        track: Option<&TrackRef>,
    ) -> Result<PlaybackSource, ProviderError> {
        let Some(track_ref) = track else {
            return Ok(self.open_external());
        };

        if track_ref.provider != ProviderId::YouTubeMusic {
            return Err(ProviderError::InvalidInput(format!(
                "refusing cross-provider handoff: track belongs to {}, expected youtube_music",
                track_ref.provider
            )));
        }

        let opaque = track_ref.opaque_id.trim();
        if opaque.is_empty() {
            return Ok(self.open_external());
        }

        if opaque.contains("://") {
            let validated = validate_youtube_music_url(opaque)?;
            return Ok(PlaybackSource::ExternalOnly {
                url: validated.into(),
                reason: EXTERNAL_HANDOFF_REASON.to_string(),
            });
        }

        if is_valid_youtube_video_id(opaque) {
            let validated =
                validate_youtube_music_url(&format!("https://music.youtube.com/watch?v={opaque}"))?;
            return Ok(PlaybackSource::ExternalOnly {
                url: validated.into(),
                reason: EXTERNAL_HANDOFF_REASON.to_string(),
            });
        }

        Err(ProviderError::InvalidInput(
            "YouTube Music track reference must be an 11-character video ID or https://music.youtube.com/ URL"
                .to_string(),
        ))
    }

    /// Fails closed for native provider auth under `ADR-002`; official YouTube Data API v3
    /// authorization happens exclusively through the platform OAuth 2.0 + PKCE system browser flow.
    pub fn begin_auth(&self) -> Result<Url, ProviderError> {
        Err(Self::blocked_error())
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }
}

impl Default for YouTubeMusicProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for YouTubeMusicProvider {
    fn id(&self) -> ProviderId {
        ProviderId::YouTubeMusic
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
            provider: ProviderId::YouTubeMusic,
            status: PolicyStatus::Blocked,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes: "Blocked for native audio extraction (ADR-002): Google/YouTube provides no \
                    official public third-party YouTube Music streaming API. Only official \
                    YouTube Data API v3 metadata, the visible official YouTube IFrame Player, \
                    and external browser handoff to https://music.youtube.com/ are permitted."
                .to_string(),
        }
    }

    fn account_status(&self) -> AccountStatus {
        AccountStatus::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }

    async fn search(&self, _query: &str, _page: PageRequest) -> Result<SearchResult, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn library_tracks(&self, _page: PageRequest) -> Result<Page<Track>, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn playlists(&self, _page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        Err(Self::blocked_error())
    }

    async fn resolve_playback(&self, _track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        Err(Self::blocked_error())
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
    async fn every_streaming_library_and_auth_operation_fails_closed_with_adr002() {
        let provider = YouTubeMusicProvider::new_default();
        assert_eq!(provider.id(), ProviderId::YouTubeMusic);
        assert_eq!(provider.external_url(), "https://music.youtube.com/");

        // Honest capability descriptor
        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::Unavailable);
        assert!(!caps.search);
        assert!(!caps.library);
        assert!(!caps.playlists);
        assert!(!caps.likes);
        assert!(!caps.playlist_mutations);
        assert!(!caps.seek);
        assert!(!caps.background_playback);
        assert!(!caps.quality_selection);
        assert!(!caps.offline_cache);
        assert!(!caps.dsp_allowed);

        // PolicyGate declares Blocked and rejects mixing and DSP
        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::YouTubeMusic);
        assert_eq!(gate.status, PolicyStatus::Blocked);
        assert!(gate.is_blocked());
        assert_eq!(gate.adr_ref, ADR_REF);
        assert!(!gate.allows_multi_service_search);
        assert!(!gate.allows_multi_service_queue);
        assert!(!gate.allows_audio_cache);
        assert!(!gate.allows_dsp_pipeline);
        assert!(gate.requires_attribution);
        assert!(gate.requires_written_approval);

        let local_gate = PolicyGate::default_for(ProviderId::Local);
        assert!(!MultiServicePolicy::can_combine_queue(&gate, &gate));
        assert!(!MultiServicePolicy::can_combine_queue(&local_gate, &gate));
        assert!(!MultiServicePolicy::can_combine_search(&[&gate]));
        assert!(!MultiServicePolicy::can_combine_search(&[
            &local_gate,
            &gate
        ]));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            PlaybackBackend::NativeAuthorized
        ));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            caps.playback_backend
        ));

        // Account status is explicitly Blocked referencing ADR-002
        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("ADR-002"));
                assert!(reason.contains("stream extraction"));
                assert!(reason.contains("https://music.youtube.com/"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        let assert_adr002_blocked = |err: ProviderError| match err {
            ProviderError::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("ADR-002"));
                assert!(reason.contains("YouTube API Services Terms of Service"));
            }
            other => panic!("expected ProviderError::Blocked, got {other:?}"),
        };

        assert_adr002_blocked(
            provider
                .begin_auth()
                .expect_err("auth must fail closed under ADR-002"),
        );
        assert_adr002_blocked(
            provider
                .search("synthwave", PageRequest::default())
                .await
                .expect_err("search must fail closed under ADR-002"),
        );
        assert_adr002_blocked(
            provider
                .library_tracks(PageRequest::default())
                .await
                .expect_err("library_tracks must fail closed under ADR-002"),
        );
        assert_adr002_blocked(
            provider
                .playlists(PageRequest::default())
                .await
                .expect_err("playlists must fail closed under ADR-002"),
        );

        let track_ref = TrackRef::new(
            ProviderId::YouTubeMusic,
            AccountId::new("acct"),
            "dQw4w9WgXcQ",
        );
        assert_adr002_blocked(
            provider
                .resolve_playback(&track_ref)
                .await
                .expect_err("resolve_playback must fail closed under ADR-002"),
        );

        assert!(provider.disconnect().await.is_ok());
    }

    #[test]
    fn youtube_video_id_validation_enforces_canonical_format() {
        assert!(is_valid_youtube_video_id("dQw4w9WgXcQ"));
        assert!(is_valid_youtube_video_id("abc_123-XYZ"));
        assert!(!is_valid_youtube_video_id("short"));
        assert!(!is_valid_youtube_video_id("toolong123456"));
        assert!(!is_valid_youtube_video_id("bad/char123"));
        assert!(!is_valid_youtube_video_id("dQw4w9WgXc!"));
    }

    #[test]
    fn external_handoff_returns_youtube_music_url_and_validates_strictly() {
        let provider = YouTubeMusicProvider::new_default();

        match provider.open_external() {
            PlaybackSource::ExternalOnly { url, reason } => {
                assert_eq!(url, "https://music.youtube.com/");
                assert!(reason.contains("ADR-002"));
            }
            other => panic!("expected ExternalOnly, got {other:?}"),
        }

        assert!(matches!(
            provider.open_external_for_track(None),
            Ok(PlaybackSource::ExternalOnly { ref url, .. })
                if url == "https://music.youtube.com/"
        ));

        let valid_id_ref = TrackRef::new(
            ProviderId::YouTubeMusic,
            AccountId::new("acct"),
            "dQw4w9WgXcQ",
        );
        assert!(matches!(
            provider.open_external_for_track(Some(&valid_id_ref)),
            Ok(PlaybackSource::ExternalOnly { ref url, .. })
                if url == "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
        ));

        let valid_url_ref = TrackRef::new(
            ProviderId::YouTubeMusic,
            AccountId::new("acct"),
            "https://music.youtube.com/playlist?list=PL12345",
        );
        assert!(matches!(
            provider.open_external_for_track(Some(&valid_url_ref)),
            Ok(PlaybackSource::ExternalOnly { ref url, .. })
                if url == "https://music.youtube.com/playlist?list=PL12345"
        ));

        // Cross-provider TrackRef is rejected
        let local_ref = TrackRef::local("song-1");
        assert!(matches!(
            provider.open_external_for_track(Some(&local_ref)),
            Err(ProviderError::InvalidInput(_))
        ));

        // Spoofed/insecure URLs are rejected
        let invalid_urls = [
            "http://music.youtube.com/",
            "https://music.youtube.com.evil.org/watch?v=dQw4w9WgXcQ",
            "https://user:pass@music.youtube.com/",
            "https://evil.example.com/watch?v=dQw4w9WgXcQ",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "",
        ];
        for bad in invalid_urls {
            assert!(
                matches!(
                    validate_youtube_music_url(bad),
                    Err(ProviderError::InvalidInput(_))
                ),
                "expected invalid YouTube Music URL to be rejected: {bad}"
            );
        }
    }
}
