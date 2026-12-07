//! YouTube Music provider adapter (`ProviderId::YouTubeMusic`).
//!
//! # Default Compliance Gate (`ADR-002` — Native Streaming BLOCKED by Default)
//!
//! By default, native YouTube Music audio streaming, catalog search, library synchronization,
//! and in-app authentication are **BLOCKED** under `ADR-002`:
//! 1. Google/YouTube does not provide an official public third-party YouTube Music
//!    streaming API.
//! 2. YouTube API Services Terms of Service and Developer Policies prohibit separating
//!    audio from video, extracting audio streams, circumventing DRM or access controls,
//!    blocking advertisements, caching/downloading audio for offline playback, and running
//!    hidden or background players.
//! 3. A consumer YouTube Premium subscription does not authorize third-party clients to
//!    bypass these restrictions.
//!
//! # Optional User Opt-In: Connect at Your Own Risk (BYO Local `yt-dlp`)
//!
//! Users who explicitly acknowledge YouTube's Terms of Service risk may opt into
//! [`YouTubeOptInConfig`] (`enabled: true`, `risk_acknowledged: true`) to delegate search and
//! non-DRM audio stream URL resolution to their **own locally installed `yt-dlp` binary**.
//! ZeroLog bundles zero stream-extraction, cipher-decryption, ad-blocking, or DRM-bypass code
//! and never executes shell commands (`Command::new` with fixed argument arrays only).

use std::net::IpAddr;
use std::process::Command;

use async_trait::async_trait;
use nmp_core::{
    AccountId, AccountStatus, ArtworkRef, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist,
    PolicyGate, PolicyStatus, ProviderId, Track, TrackRef,
};
use parking_lot::RwLock;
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

/// Architecture Decision Record governing YouTube Music integration.
pub const ADR_REF: &str = "docs/adr/ADR-002-youtube-music.md";

/// Default local external resolver binary name when user opts into at-your-own-risk mode.
pub const DEFAULT_YT_RESOLVER_BINARY: &str = "yt-dlp";

/// Human-readable policy error explaining why YouTube Music native streaming is blocked by default.
pub const BLOCKED_REASON: &str = "YouTube Music native streaming, search, library sync, and \
    authentication are BLOCKED by default (ADR-002): Google/YouTube provides no official public \
    third-party YouTube Music streaming API, and YouTube API Services Terms of Service \
    strictly forbid stream extraction, audio/video separation, DRM circumvention, ad \
    blocking, offline audio caching, and background playback. Only external browser \
    handoff to https://music.youtube.com/ is active by default — or enable 'Connect at your own \
    risk' with your own local yt-dlp binary.";

/// Human-readable explanation attached to [`PlaybackSource::ExternalOnly`] handoffs.
pub const EXTERNAL_HANDOFF_REASON: &str =
    "YouTube Music native streaming is blocked by default (ADR-002); \
    opening https://music.youtube.com/ in your external browser is the default handoff.";

/// Explicit user opt-in configuration for connecting YouTube Music at the user's own risk
/// using a locally installed `yt-dlp` executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YouTubeOptInConfig {
    /// Must be `true` to activate opt-in mode.
    pub enabled: bool,
    /// Must be `true` confirming the user explicitly accepted YouTube ToS risk.
    pub risk_acknowledged: bool,
    /// Executable name or absolute path to the user's locally installed `yt-dlp` binary.
    pub resolver_binary: String,
}

impl Default for YouTubeOptInConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            risk_acknowledged: false,
            resolver_binary: DEFAULT_YT_RESOLVER_BINARY.to_string(),
        }
    }
}

impl YouTubeOptInConfig {
    /// Validates that the user explicitly enabled opt-in mode, acknowledged ToS risks,
    /// and supplied a syntactically safe local executable path/name.
    pub fn validate(&self) -> Result<(), ProviderError> {
        if !self.enabled || !self.risk_acknowledged {
            return Err(ProviderError::Blocked {
                reason: "YouTube Music opt-in requires explicit risk acknowledgement \
                    ('Connect at your own risk')."
                    .to_string(),
                adr_ref: ADR_REF.to_string(),
            });
        }
        let bin = self.resolver_binary.trim();
        if bin.is_empty()
            || bin.len() > 512
            || bin
                .bytes()
                .any(|b| b < 0x20 || b == 0x7f || matches!(b, b';' | b'|' | b'&' | b'$' | b'`'))
        {
            return Err(ProviderError::InvalidInput(
                "Resolver binary path must be non-empty and free of control or shell characters"
                    .to_string(),
            ));
        }
        Ok(())
    }
}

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

/// Validates a resolved remote media stream URL returned by the user's local resolver
/// (strictly `https://`, no embedded credentials, no loopback/private/link-local SSRF targets).
pub fn validate_resolved_stream_url(raw: &str) -> Result<Url, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ProviderError::InvalidInput(
            "Resolved stream URL must be non-empty and free of control characters".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|_| {
        ProviderError::InvalidInput("Resolved stream URL is not a valid URL".to_string())
    })?;
    if parsed.scheme() != "https" {
        return Err(ProviderError::InvalidInput(
            "Resolved stream URL must strictly use https://".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "Resolved stream URL must not contain embedded credentials".to_string(),
        ));
    }
    match parsed.host() {
        Some(Host::Domain(domain)) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            if lower.is_empty()
                || lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
            {
                return Err(ProviderError::InvalidInput(
                    "Resolved stream URL host is not a public internet domain".to_string(),
                ));
            }
        }
        Some(Host::Ipv4(ip)) => {
            if is_disallowed_ip(IpAddr::V4(ip)) {
                return Err(ProviderError::InvalidInput(
                    "Resolved stream URL points to a private or loopback IPv4 address".to_string(),
                ));
            }
        }
        Some(Host::Ipv6(ip)) => {
            if is_disallowed_ip(IpAddr::V6(ip)) {
                return Err(ProviderError::InvalidInput(
                    "Resolved stream URL points to a private or loopback IPv6 address".to_string(),
                ));
            }
        }
        None => {
            return Err(ProviderError::InvalidInput(
                "Resolved stream URL must include a host".to_string(),
            ));
        }
    }
    Ok(parsed)
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Validates a canonical 11-character YouTube video identifier (`[A-Za-z0-9_-]{11}`).
fn is_valid_youtube_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Parses a single JSON line emitted by `yt-dlp --flat-playlist --dump-json`.
pub fn parse_yt_dlp_search_line(line: &str) -> Option<Track> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let id = value.get("id")?.as_str()?.trim();
    if !is_valid_youtube_video_id(id) {
        return None;
    }
    let title = value
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(id)
        .to_string();
    let artist = value
        .get("artist")
        .or_else(|| value.get("channel"))
        .or_else(|| value.get("uploader"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("YouTube Music")
        .to_string();
    let album = value
        .get("album")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("YouTube Music (BYO yt-dlp)")
        .to_string();
    let duration_ms = value
        .get("duration")
        .and_then(|v| v.as_f64())
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| (d * 1_000.0).round() as u64)
        .unwrap_or(0);
    let artwork = value
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("https://"))
        .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
        .unwrap_or(ArtworkRef::None);

    Some(Track {
        id: TrackRef::new(ProviderId::YouTubeMusic, AccountId::new("yt-opt-in"), id),
        title,
        artist,
        album,
        album_artist: None,
        track_number: None,
        disc_number: None,
        duration_ms,
        year: None,
        genre: None,
        artwork,
        codec: Some("Opus / AAC (BYO yt-dlp)".to_string()),
        sample_rate_hz: None,
        bitrate_kbps: None,
        external_url: Some(format!("https://music.youtube.com/watch?v={id}")),
        attribution: Some("YouTube Music (BYO yt-dlp)".to_string()),
        replay_gain_db: None,
    })
}

/// YouTube Music provider adapter enforcing `ADR-002` fail-closed defaults with an
/// explicit user opt-in ("Connect at your own risk") path backed by the user's own local `yt-dlp`.
#[derive(Debug)]
pub struct YouTubeMusicProvider {
    external_url: String,
    opt_in: RwLock<Option<YouTubeOptInConfig>>,
}

impl Clone for YouTubeMusicProvider {
    fn clone(&self) -> Self {
        Self {
            external_url: self.external_url.clone(),
            opt_in: RwLock::new(self.opt_in.read().clone()),
        }
    }
}

impl YouTubeMusicProvider {
    /// Constructs the default policy-blocked [`YouTubeMusicProvider`].
    pub fn new_default() -> Self {
        Self {
            external_url: OFFICIAL_YOUTUBE_MUSIC_URL.to_string(),
            opt_in: RwLock::new(None),
        }
    }

    /// Enables at-your-own-risk mode using the user's own locally installed `yt-dlp` binary.
    ///
    /// Fails closed unless `config.enabled == true` and `config.risk_acknowledged == true`.
    pub fn enable_at_own_risk(&self, config: YouTubeOptInConfig) -> Result<(), ProviderError> {
        config.validate()?;
        let normalized = YouTubeOptInConfig {
            enabled: true,
            risk_acknowledged: true,
            resolver_binary: config.resolver_binary.trim().to_string(),
        };
        *self.opt_in.write() = Some(normalized);
        Ok(())
    }

    /// Disables at-your-own-risk mode and restores the default fail-closed `ADR-002` block.
    pub fn disable_at_own_risk(&self) {
        *self.opt_in.write() = None;
    }

    /// Returns whether the user has explicitly enabled at-your-own-risk mode.
    pub fn is_opt_in_enabled(&self) -> bool {
        self.opt_in.read().is_some()
    }

    /// Returns the active opt-in configuration, if enabled.
    pub fn opt_in_config(&self) -> Option<YouTubeOptInConfig> {
        self.opt_in.read().clone()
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

    /// Fails closed for OAuth / authentication under `ADR-002` (even in opt-in mode, no Google
    /// password or browser cookie theft is performed).
    pub fn begin_auth(&self) -> Result<Url, ProviderError> {
        Err(Self::blocked_error())
    }

    fn blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }

    fn canonical_watch_url(track: &TrackRef) -> Result<String, ProviderError> {
        if track.provider != ProviderId::YouTubeMusic {
            return Err(ProviderError::InvalidInput(format!(
                "track belongs to {}, expected youtube_music",
                track.provider
            )));
        }
        let opaque = track.opaque_id.trim();
        if is_valid_youtube_video_id(opaque) {
            return Ok(format!("https://music.youtube.com/watch?v={opaque}"));
        }
        if opaque.contains("://") {
            let validated = validate_youtube_music_url(opaque)?;
            return Ok(validated.into());
        }
        Err(ProviderError::InvalidInput(
            "YouTube Music track reference must be an 11-character video ID or https://music.youtube.com/ URL"
                .to_string(),
        ))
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
        if self.is_opt_in_enabled() {
            CapabilitySet {
                search: true,
                library: false,
                playlists: false,
                likes: false,
                playlist_mutations: false,
                seek: true,
                background_playback: true,
                quality_selection: true,
                offline_cache: false,
                dsp_allowed: false,
                playback_backend: PlaybackBackend::NativeAuthorized,
            }
        } else {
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
    }

    fn policy_gate(&self) -> PolicyGate {
        if let Some(cfg) = self.opt_in_config() {
            PolicyGate {
                provider: ProviderId::YouTubeMusic,
                status: PolicyStatus::UserAuthorizedServer,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: false,
                adr_ref: ADR_REF.to_string(),
                notes: format!(
                    "Connected at your own risk via user-installed local resolver '{}'. \
                     YouTube Terms of Service prohibit third-party audio extraction; user \
                     assumes sole responsibility. Zero DRM bypass, zero offline caching.",
                    cfg.resolver_binary
                ),
            }
        } else {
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
                notes: "Blocked by default (ADR-002): Google/YouTube provides no official public \
                        third-party YouTube Music streaming API, and YouTube API Services ToS \
                        prohibits stream extraction, DRM circumvention, ad blocking, and \
                        background playback. Optional 'Connect at your own risk' (BYO local yt-dlp) \
                        is available with explicit user risk acknowledgement."
                    .to_string(),
            }
        }
    }

    fn account_status(&self) -> AccountStatus {
        if let Some(cfg) = self.opt_in_config() {
            AccountStatus::Connected {
                display_name: format!("At Your Own Risk ({})", cfg.resolver_binary),
            }
        } else {
            AccountStatus::Blocked {
                reason: BLOCKED_REASON.to_string(),
                adr_ref: ADR_REF.to_string(),
            }
        }
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let Some(cfg) = self.opt_in_config() else {
            return Err(Self::blocked_error());
        };
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            return Ok(SearchResult::default());
        }
        let limit = page.limit.clamp(1, 25);
        let binary = cfg.resolver_binary;

        let output = tokio::task::spawn_blocking(move || {
            Command::new(&binary)
                .args([
                    "--flat-playlist",
                    "--dump-json",
                    "--no-warnings",
                    "--skip-download",
                    &format!("ytsearch{limit}:{trimmed}"),
                ])
                .output()
        })
        .await
        .map_err(|e| ProviderError::Network(format!("yt-dlp search task failed: {e}")))?
        .map_err(|e| {
            ProviderError::Network(format!(
                "failed to execute local yt-dlp binary (install yt-dlp locally or verify path): {e}"
            ))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Network(format!(
                "local yt-dlp search exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let tracks: Vec<Track> = stdout
            .lines()
            .filter_map(parse_yt_dlp_search_line)
            .collect();

        Ok(SearchResult {
            tracks: Page::from_items(tracks),
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
        })
    }

    async fn library_tracks(&self, _page: PageRequest) -> Result<Page<Track>, ProviderError> {
        if self.is_opt_in_enabled() {
            Ok(Page::empty())
        } else {
            Err(Self::blocked_error())
        }
    }

    async fn playlists(&self, _page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        if self.is_opt_in_enabled() {
            Ok(Page::empty())
        } else {
            Err(Self::blocked_error())
        }
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        let Some(cfg) = self.opt_in_config() else {
            return Err(Self::blocked_error());
        };
        let watch_url = Self::canonical_watch_url(track)?;
        let binary = cfg.resolver_binary;

        let output = tokio::task::spawn_blocking(move || {
            Command::new(&binary)
                .args([
                    "-f",
                    "bestaudio/best",
                    "--get-url",
                    "--no-playlist",
                    "--no-warnings",
                    &watch_url,
                ])
                .output()
        })
        .await
        .map_err(|e| ProviderError::Network(format!("yt-dlp resolve task failed: {e}")))?
        .map_err(|e| {
            ProviderError::Network(format!(
                "failed to execute local yt-dlp binary (install yt-dlp locally or verify path): {e}"
            ))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Network(format!(
                "local yt-dlp stream resolution exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let first_url = stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .ok_or_else(|| {
                ProviderError::Upstream(
                    404,
                    "local yt-dlp returned no playable audio URL".to_string(),
                )
            })?;

        let validated = validate_resolved_stream_url(first_url)?;
        Ok(PlaybackSource::AuthorizedHttpStream {
            url: validated.into(),
            content_type: Some("audio/webm".to_string()),
            is_live: false,
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        self.disable_at_own_risk();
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
        assert!(!provider.is_opt_in_enabled());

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

    #[tokio::test]
    async fn at_your_own_risk_opt_in_requires_explicit_acknowledgement_and_reverts_cleanly() {
        let provider = YouTubeMusicProvider::new_default();

        // Reject without explicit risk acknowledgement
        let unacked = YouTubeOptInConfig {
            enabled: true,
            risk_acknowledged: false,
            resolver_binary: "yt-dlp".to_string(),
        };
        assert!(matches!(
            provider.enable_at_own_risk(unacked),
            Err(ProviderError::Blocked { .. })
        ));
        assert!(!provider.is_opt_in_enabled());

        // Reject shell injection characters in binary path
        let injected = YouTubeOptInConfig {
            enabled: true,
            risk_acknowledged: true,
            resolver_binary: "yt-dlp; rm -rf /".to_string(),
        };
        assert!(matches!(
            provider.enable_at_own_risk(injected),
            Err(ProviderError::InvalidInput(_))
        ));
        assert!(!provider.is_opt_in_enabled());

        // Accept explicit opt-in
        let valid = YouTubeOptInConfig {
            enabled: true,
            risk_acknowledged: true,
            resolver_binary: "/usr/local/bin/yt-dlp".to_string(),
        };
        provider
            .enable_at_own_risk(valid)
            .expect("explicit opt-in should succeed");
        assert!(provider.is_opt_in_enabled());
        assert!(provider.capabilities().search);
        assert_eq!(
            provider.capabilities().playback_backend,
            PlaybackBackend::NativeAuthorized
        );
        assert!(!provider.policy_gate().is_blocked());
        assert!(!provider.policy_gate().allows_multi_service_queue);
        assert!(!provider.policy_gate().allows_audio_cache);
        assert!(matches!(
            provider.account_status(),
            AccountStatus::Connected { ref display_name }
                if display_name.contains("At Your Own Risk")
        ));

        // Disconnect reverts to default blocked state
        provider.disconnect().await.expect("disconnect ok");
        assert!(!provider.is_opt_in_enabled());
        assert!(provider.policy_gate().is_blocked());
        assert_eq!(
            provider.capabilities().playback_backend,
            PlaybackBackend::Unavailable
        );
    }

    #[test]
    fn yt_dlp_search_parser_and_stream_url_ssrf_guard() {
        let json_line = r#"{"id":"dQw4w9WgXcQ","title":"Alpine Pulse","channel":"ZeroLog Lab","duration":213.4,"thumbnail":"https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"}"#;
        let track = parse_yt_dlp_search_line(json_line).expect("valid yt-dlp json line");
        assert_eq!(track.id.provider, ProviderId::YouTubeMusic);
        assert_eq!(track.id.opaque_id, "dQw4w9WgXcQ");
        assert_eq!(track.title, "Alpine Pulse");
        assert_eq!(track.artist, "ZeroLog Lab");
        assert_eq!(track.duration_ms, 213_400);
        assert_eq!(
            track.external_url.as_deref(),
            Some("https://music.youtube.com/watch?v=dQw4w9WgXcQ")
        );

        assert!(validate_resolved_stream_url(
            "https://rr1---sn-example.googlevideo.com/videoplayback?id=123"
        )
        .is_ok());

        for bad in [
            "http://rr1.googlevideo.com/videoplayback",
            "https://127.0.0.1/stream",
            "https://169.254.169.254/latest/meta-data",
            "https://localhost/stream",
            "file:///etc/passwd",
        ] {
            assert!(
                validate_resolved_stream_url(bad).is_err(),
                "must reject unsafe resolved stream URL: {bad}"
            );
        }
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
