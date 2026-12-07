//! Spotify provider adapter (`ProviderId::Spotify`).
//!
//! # Compliance Gate (`ADR-003` — Spotify Developer Policy III.5 / III.7 / III.11)
//!
//! Spotify Developer Policy enforces strict distribution and audio-handling constraints:
//! - **Section III.5 (No Multi-Service Integration):** Prohibits creating any product or
//!   service integrated with streams or content from another service without prior written
//!   approval.
//! - **Section III.7 (No Audio Mixing or Overlap):** Prohibits segueing, mixing, re-mixing,
//!   or overlapping Spotify content with any other audio content (including other Spotify
//!   tracks) and prohibits DSP modification of Spotify audio.
//! - **Section III.11 (No Core UX Replication):** Prohibits mimicking, replicating, or
//!   attempting to replace a core user experience of Spotify without prior written permission.
//!
//! ## Build-Profile Enforcement
//! - **Default `multi-service` build (`not(feature = "spotify-standalone")`):**
//!   `SpotifyProvider` declares `PolicyStatus::RequiresApproval`, surfaces a policy-blocked
//!   account status, refuses all search, library, playlist, auth, and playback/streaming
//!   operations with an explicit [`ProviderError::Blocked`] citing Spotify Developer Policy
//!   III.5/III.7/III.11 and `ADR-003`, and permits safe external browser handoff
//!   ([`SpotifyProvider::open_external`]) to `https://open.spotify.com/` only.
//! - **Isolated standalone build (`#[cfg(feature = "spotify-standalone")]`):**
//!   Exposes standalone-only Spotify Web API / PKCE OAuth 2.0 contract types
//!   (`SpotifyStandaloneConfig`, `SpotifyMetadataBoundary`, `SpotifyConnectDevice`,
//!   `SpotifyConnectCommand`, `SpotifyControlRequest`) strictly bounded to official
//!   Spotify Web API / Spotify Connect control (`PlaybackBackend::RemoteControl`), with
//!   zero DRM bypass, zero raw audio stream extraction, zero multi-service mixing, and
//!   zero telemetry.

#[cfg(feature = "spotify-standalone")]
use std::fmt;

use async_trait::async_trait;
#[cfg(feature = "spotify-standalone")]
use nmp_auth::{
    build_authorization_url, validate_loopback_redirect, verify_oauth_callback, OAuthConfig,
    PkceChallenge,
};
use nmp_core::{
    AccountStatus, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate,
    PolicyStatus, ProviderId, Track, TrackRef,
};
#[cfg(feature = "spotify-standalone")]
use parking_lot::RwLock;
#[cfg(feature = "spotify-standalone")]
use serde::{Deserialize, Serialize};
#[cfg(feature = "spotify-standalone")]
use serde_json::{json, Value};
use url::{Host, Url};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Official Spotify Web API v1 base URL.
pub const OFFICIAL_API_BASE_URL: &str = "https://api.spotify.com/v1";

/// Official Spotify OAuth 2.0 authorization endpoint (Authorization Code + PKCE).
pub const OFFICIAL_AUTH_URL: &str = "https://accounts.spotify.com/authorize";

/// Official Spotify OAuth 2.0 token endpoint.
pub const OFFICIAL_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";

/// Official Spotify web player base URL permitted for external browser handoff.
pub const OFFICIAL_OPEN_URL: &str = "https://open.spotify.com/";

/// Official Spotify Developer Policy URL.
pub const OFFICIAL_DEVELOPER_POLICY_URL: &str = "https://developer.spotify.com/policy";

/// Official Spotify Web API documentation URL.
pub const OFFICIAL_WEB_API_DOCS_URL: &str = "https://developer.spotify.com/documentation/web-api";

/// Architecture Decision Record governing Spotify compliance and profile isolation.
pub const ADR_REF: &str = "docs/adr/ADR-003-spotify.md";

/// Compile-time zero-telemetry guarantee for all Spotify provider paths.
pub const TELEMETRY_ENABLED: bool = false;

const _: () = assert!(!TELEMETRY_ENABLED);

/// Policy refusal reason returned in default `multi-service` builds.
pub const POLICY_BLOCKED_REASON: &str = "Spotify is policy-blocked in multi-service builds \
    (ADR-003 / Spotify Developer Policy III.5, III.7, III.11): integrating Spotify alongside \
    other music services, mixing/overlapping Spotify audio, or replicating core Spotify \
    experiences requires prior written Spotify approval. Playback, streaming, search, library \
    sync, and authentication are refused; only external browser handoff to \
    https://open.spotify.com/ is permitted.";

/// Human-readable explanation attached to [`PlaybackSource::ExternalOnly`] handoffs.
pub const EXTERNAL_HANDOFF_REASON: &str = "Spotify multi-service streaming is blocked \
    (ADR-003 / Spotify Developer Policy III.5, III.7, III.11); opening Spotify in your \
    external browser via https://open.spotify.com/ is the only permitted handoff.";

/// Minimal Spotify OAuth scopes permitted in `spotify-standalone` builds (ADR-003 Section 3).
#[cfg(feature = "spotify-standalone")]
pub const SPOTIFY_MINIMAL_SCOPES: &[&str] = &[
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "user-library-read",
    "playlist-read-private",
];

/// Maximum page limit clamped by Spotify Web API listing/search requests.
#[cfg(feature = "spotify-standalone")]
pub const SPOTIFY_MAX_PAGE_LIMIT: u32 = 50;

/// Strictly validates that `raw` is an `https://` URL targeting `open.spotify.com`
/// with no embedded credentials or ASCII control characters.
pub fn validate_spotify_external_url(raw: &str) -> Result<Url, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ProviderError::InvalidInput(
            "Spotify external URL must be non-empty and free of control characters".to_string(),
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|_| {
        ProviderError::InvalidInput(
            "Spotify external URL must be a valid https://open.spotify.com/ URL".to_string(),
        )
    })?;

    if parsed.scheme() != "https" {
        return Err(ProviderError::InvalidInput(
            "Spotify external URLs must strictly use https://".to_string(),
        ));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "Spotify external URLs must not contain embedded credentials".to_string(),
        ));
    }

    let is_open_spotify = matches!(
        parsed.host(),
        Some(Host::Domain(domain))
            if domain.trim_end_matches('.').eq_ignore_ascii_case("open.spotify.com")
    );

    if !is_open_spotify {
        return Err(ProviderError::InvalidInput(
            "Spotify external URL host must be open.spotify.com".to_string(),
        ));
    }

    Ok(parsed)
}

/// Validates a Spotify base62 entity identifier (alphanumeric, 1..=64 ASCII characters).
fn is_valid_spotify_id(id: &str) -> bool {
    let len = id.len();
    (1..=64).contains(&len) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Parses a canonical `spotify:<kind>:<id>` URI into `(kind, id)`.
fn parse_spotify_uri(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("spotify:")?;
    let (kind, id) = rest.split_once(':')?;
    if matches!(kind, "track" | "album" | "playlist" | "artist") && is_valid_spotify_id(id) {
        Some((kind, id))
    } else {
        None
    }
}

/// Resolves an optional Spotify [`TrackRef`] into a validated `https://open.spotify.com/...` URL.
///
/// Rejects references belonging to any non-Spotify provider to prevent cross-provider mixing.
pub fn resolve_external_handoff_url(track: Option<&TrackRef>) -> Result<Url, ProviderError> {
    let Some(track_ref) = track else {
        return validate_spotify_external_url(OFFICIAL_OPEN_URL);
    };

    if track_ref.provider != ProviderId::Spotify {
        return Err(ProviderError::InvalidInput(format!(
            "refusing cross-provider handoff: track belongs to {}, expected spotify",
            track_ref.provider
        )));
    }

    let opaque = track_ref.opaque_id.trim();
    if opaque.is_empty() {
        return validate_spotify_external_url(OFFICIAL_OPEN_URL);
    }

    if opaque.contains("://") {
        return validate_spotify_external_url(opaque);
    }

    if let Some((kind, id)) = parse_spotify_uri(opaque) {
        let candidate = format!("https://open.spotify.com/{kind}/{id}");
        return validate_spotify_external_url(&candidate);
    }

    if is_valid_spotify_id(opaque) {
        let candidate = format!("https://open.spotify.com/track/{opaque}");
        return validate_spotify_external_url(&candidate);
    }

    Err(ProviderError::InvalidInput(
        "Spotify track reference must be a base62 ID, spotify:<kind>:<id> URI, or https://open.spotify.com/ URL"
            .to_string(),
    ))
}

// ============================================================================
// Standalone-Only Spotify Web API & PKCE OAuth Contract Types
// ============================================================================

/// Standalone-only public desktop OAuth 2.0 (PKCE S256) configuration for Spotify Web API.
///
/// Intentionally omits any `client_secret` field: native desktop clients are public OAuth
/// clients (RFC 8252 + RFC 7636) and must never embed confidential secrets.
/// Telemetry is structurally disabled ([`TELEMETRY_ENABLED`] == `false`).
#[cfg(feature = "spotify-standalone")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyStandaloneConfig {
    /// Dedicated Spotify Developer Application Client ID (Policy VII: never reuse across apps).
    pub client_id: String,
    /// Strict RFC 8252 loopback redirect URI (`http://127.0.0.1:<port>/...` or `http://[::1]:<port>/...`).
    pub redirect_uri: String,
    /// Official Spotify Web API base URL (`https://api.spotify.com/v1`).
    pub api_base_url: String,
    /// Official Spotify OAuth authorization endpoint (`https://accounts.spotify.com/authorize`).
    pub auth_url: String,
    /// Official Spotify OAuth token endpoint (`https://accounts.spotify.com/api/token`).
    pub token_url: String,
    /// Minimal requested OAuth scopes.
    pub scopes: Vec<String>,
    /// Optional ISO 3166-1 alpha-2 market code (e.g., `"CH"`).
    pub market: Option<String>,
}

#[cfg(feature = "spotify-standalone")]
impl SpotifyStandaloneConfig {
    /// Creates a validated [`SpotifyStandaloneConfig`] pointing to official Spotify endpoints
    /// with minimal scopes and Switzerland (`CH`) default market.
    pub fn new(
        client_id: impl Into<String>,
        redirect_uri: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let config = Self {
            client_id: client_id.into().trim().to_string(),
            redirect_uri: redirect_uri.into().trim().to_string(),
            api_base_url: OFFICIAL_API_BASE_URL.to_string(),
            auth_url: OFFICIAL_AUTH_URL.to_string(),
            token_url: OFFICIAL_TOKEN_URL.to_string(),
            scopes: SPOTIFY_MINIMAL_SCOPES
                .iter()
                .map(|&s| s.to_string())
                .collect(),
            market: Some("CH".to_string()),
        };
        config.validate()?;
        Ok(config)
    }

    /// Validates endpoints, public `client_id`, literal loopback `redirect_uri`, and optional `market`.
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.client_id.trim().is_empty() {
            return Err(ProviderError::InvalidInput(
                "Spotify standalone client_id must not be empty".to_string(),
            ));
        }

        validate_https_api_url(&self.api_base_url, "api_base_url")?;
        validate_https_api_url(&self.auth_url, "auth_url")?;
        validate_https_api_url(&self.token_url, "token_url")?;

        validate_loopback_redirect(&self.redirect_uri).map_err(|err| {
            ProviderError::InvalidInput(format!("invalid Spotify loopback redirect_uri: {err}"))
        })?;

        if let Some(ref market) = self.market {
            let valid_market = market.len() == 2 && market.bytes().all(|b| b.is_ascii_uppercase());
            if !valid_market {
                return Err(ProviderError::InvalidInput(
                    "Spotify market code must be a 2-letter uppercase ISO 3166-1 alpha-2 code"
                        .to_string(),
                ));
            }
        }

        Ok(())
    }

    /// Converts this standalone configuration into a public PKCE-enforced [`OAuthConfig`].
    pub fn to_oauth_config(&self) -> Result<OAuthConfig, ProviderError> {
        self.validate()?;
        Ok(OAuthConfig {
            provider: ProviderId::Spotify,
            client_id: self.client_id.trim().to_string(),
            auth_url: self.auth_url.clone(),
            token_url: self.token_url.clone(),
            redirect_uri: self.redirect_uri.clone(),
            scopes: self.scopes.clone(),
            pkce_required: true,
        })
    }

    /// Builds an RFC 7636 PKCE (`S256`) + RFC 8252 loopback authorization URL for Spotify.
    ///
    /// Guarantees `response_type=code`, `code_challenge_method=S256`, CSRF `state`,
    /// literal loopback `redirect_uri`, and zero `client_secret` or `code_verifier` leakage.
    pub fn build_pkce_auth_url(&self, pkce: &PkceChallenge) -> Result<Url, ProviderError> {
        let oauth = self.to_oauth_config()?;
        build_authorization_url(&oauth, pkce).map_err(|err| {
            ProviderError::InvalidInput(format!("failed to build Spotify PKCE auth URL: {err}"))
        })
    }

    /// Verifies the OAuth loopback callback URL in constant time against `expected_state`
    /// and returns the granted authorization code.
    pub fn verify_callback(
        &self,
        expected_state: &str,
        callback_url: &str,
    ) -> Result<String, ProviderError> {
        self.validate()?;
        verify_oauth_callback(expected_state, callback_url).map_err(|err| {
            ProviderError::InvalidInput(format!(
                "Spotify OAuth callback verification failed: {err}"
            ))
        })
    }
}

/// Descriptor for an official Spotify Connect playback target device.
#[cfg(feature = "spotify-standalone")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyConnectDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub is_restricted: bool,
    pub volume_percent: Option<u8>,
}

/// Official Spotify Connect remote-control commands (zero raw audio stream extraction).
#[cfg(feature = "spotify-standalone")]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpotifyConnectCommand {
    PlayTrack {
        spotify_uri: String,
        device_id: Option<String>,
    },
    Pause {
        device_id: Option<String>,
    },
    Resume {
        device_id: Option<String>,
    },
    NextTrack {
        device_id: Option<String>,
    },
    PreviousTrack {
        device_id: Option<String>,
    },
    SeekMs {
        position_ms: u64,
        device_id: Option<String>,
    },
    TransferPlayback {
        device_id: String,
        play: bool,
    },
}

/// Pure, deterministic HTTP request descriptor emitted by [`SpotifyMetadataBoundary`].
///
/// Targets exclusively official Spotify Web API endpoints with zero telemetry payloads.
#[cfg(feature = "spotify-standalone")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyControlRequest {
    pub method: &'static str,
    pub url: String,
    pub body: Option<Value>,
}

/// Official Spotify Web API metadata and Spotify Connect control request boundary.
///
/// Strictly enforces:
/// - Official Spotify Web API endpoints only (zero DRM bypass or stream extraction)
/// - Bounded pagination and validated Spotify URIs
/// - Mandatory Spotify backlink construction for metadata attribution (Policy II.4 / II.8)
/// - Zero telemetry
#[cfg(feature = "spotify-standalone")]
#[derive(Clone, Debug)]
pub struct SpotifyMetadataBoundary {
    config: SpotifyStandaloneConfig,
}

#[cfg(feature = "spotify-standalone")]
impl SpotifyMetadataBoundary {
    /// Creates a new validated [`SpotifyMetadataBoundary`].
    pub fn new(config: SpotifyStandaloneConfig) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self { config })
    }

    /// Returns the underlying validated [`SpotifyStandaloneConfig`].
    pub fn config(&self) -> &SpotifyStandaloneConfig {
        &self.config
    }

    /// Builds an official `GET /v1/search` metadata request descriptor.
    pub fn search_request(
        &self,
        query: &str,
        page: &PageRequest,
    ) -> Result<SpotifyControlRequest, ProviderError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(ProviderError::InvalidInput(
                "Spotify search query must not be empty".to_string(),
            ));
        }

        let limit = page.effective_limit(SPOTIFY_MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let mut url = self.endpoint_url("/search")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("q", trimmed)
                .append_pair("type", "track")
                .append_pair("limit", &limit.to_string())
                .append_pair("offset", &offset.to_string());
            if let Some(ref market) = self.config.market {
                pairs.append_pair("market", market);
            }
        }

        Ok(SpotifyControlRequest {
            method: "GET",
            url: url.into(),
            body: None,
        })
    }

    /// Builds an official `GET /v1/me/tracks` saved library listing request descriptor.
    pub fn saved_tracks_request(
        &self,
        page: &PageRequest,
    ) -> Result<SpotifyControlRequest, ProviderError> {
        let limit = page.effective_limit(SPOTIFY_MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let mut url = self.endpoint_url("/me/tracks")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("limit", &limit.to_string())
                .append_pair("offset", &offset.to_string());
            if let Some(ref market) = self.config.market {
                pairs.append_pair("market", market);
            }
        }

        Ok(SpotifyControlRequest {
            method: "GET",
            url: url.into(),
            body: None,
        })
    }

    /// Builds an official `GET /v1/me/playlists` listing request descriptor.
    pub fn playlists_request(
        &self,
        page: &PageRequest,
    ) -> Result<SpotifyControlRequest, ProviderError> {
        let limit = page.effective_limit(SPOTIFY_MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let mut url = self.endpoint_url("/me/playlists")?;
        url.query_pairs_mut()
            .append_pair("limit", &limit.to_string())
            .append_pair("offset", &offset.to_string());

        Ok(SpotifyControlRequest {
            method: "GET",
            url: url.into(),
            body: None,
        })
    }

    /// Builds an official `GET /v1/me/player/devices` Spotify Connect device discovery request.
    pub fn devices_request(&self) -> Result<SpotifyControlRequest, ProviderError> {
        let url = self.endpoint_url("/me/player/devices")?;
        Ok(SpotifyControlRequest {
            method: "GET",
            url: url.into(),
            body: None,
        })
    }

    /// Builds an official Spotify Connect playback-control request descriptor.
    ///
    /// Never requests raw audio streams or DRM decryption keys.
    pub fn connect_command_request(
        &self,
        command: &SpotifyConnectCommand,
    ) -> Result<SpotifyControlRequest, ProviderError> {
        match command {
            SpotifyConnectCommand::PlayTrack {
                spotify_uri,
                device_id,
            } => {
                let Some((kind, id)) = parse_spotify_uri(spotify_uri.trim()) else {
                    return Err(ProviderError::InvalidInput(
                        "Spotify Connect PlayTrack requires a valid spotify:<kind>:<id> URI"
                            .to_string(),
                    ));
                };
                if kind != "track" {
                    return Err(ProviderError::InvalidInput(
                        "Spotify Connect PlayTrack requires a spotify:track:<id> URI".to_string(),
                    ));
                }
                let canonical_uri = format!("spotify:track:{id}");
                let mut url = self.endpoint_url("/me/player/play")?;
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "PUT",
                    url: url.into(),
                    body: Some(json!({ "uris": [canonical_uri] })),
                })
            }
            SpotifyConnectCommand::Pause { device_id } => {
                let mut url = self.endpoint_url("/me/player/pause")?;
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "PUT",
                    url: url.into(),
                    body: None,
                })
            }
            SpotifyConnectCommand::Resume { device_id } => {
                let mut url = self.endpoint_url("/me/player/play")?;
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "PUT",
                    url: url.into(),
                    body: None,
                })
            }
            SpotifyConnectCommand::NextTrack { device_id } => {
                let mut url = self.endpoint_url("/me/player/next")?;
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "POST",
                    url: url.into(),
                    body: None,
                })
            }
            SpotifyConnectCommand::PreviousTrack { device_id } => {
                let mut url = self.endpoint_url("/me/player/previous")?;
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "POST",
                    url: url.into(),
                    body: None,
                })
            }
            SpotifyConnectCommand::SeekMs {
                position_ms,
                device_id,
            } => {
                let mut url = self.endpoint_url("/me/player/seek")?;
                url.query_pairs_mut()
                    .append_pair("position_ms", &position_ms.to_string());
                append_optional_device_id(&mut url, device_id.as_deref())?;
                Ok(SpotifyControlRequest {
                    method: "PUT",
                    url: url.into(),
                    body: None,
                })
            }
            SpotifyConnectCommand::TransferPlayback { device_id, play } => {
                let trimmed_device = device_id.trim();
                if trimmed_device.is_empty() {
                    return Err(ProviderError::InvalidInput(
                        "Spotify Connect device_id must not be empty".to_string(),
                    ));
                }
                let url = self.endpoint_url("/me/player")?;
                Ok(SpotifyControlRequest {
                    method: "PUT",
                    url: url.into(),
                    body: Some(json!({
                        "device_ids": [trimmed_device],
                        "play": *play,
                    })),
                })
            }
        }
    }

    /// Builds a required Spotify backlink URL for metadata attribution (Policy II.4 & II.8).
    pub fn track_backlink_url(track_id: &str) -> Result<Url, ProviderError> {
        let trimmed = track_id.trim();
        if !is_valid_spotify_id(trimmed) {
            return Err(ProviderError::InvalidInput(
                "Spotify track_id must be a valid base62 identifier".to_string(),
            ));
        }
        validate_spotify_external_url(&format!("https://open.spotify.com/track/{trimmed}"))
    }

    fn endpoint_url(&self, path: &str) -> Result<Url, ProviderError> {
        let base = self.config.api_base_url.trim_end_matches('/');
        Url::parse(&format!("{base}{path}")).map_err(|err| {
            ProviderError::InvalidInput(format!("invalid Spotify Web API URL: {err}"))
        })
    }
}

#[cfg(feature = "spotify-standalone")]
fn validate_https_api_url(raw: &str, field_name: &str) -> Result<Url, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ProviderError::InvalidInput(format!(
            "Spotify {field_name} must be non-empty and free of control characters"
        )));
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        ProviderError::InvalidInput(format!("invalid Spotify {field_name}: {err}"))
    })?;
    if parsed.scheme() != "https" {
        return Err(ProviderError::InvalidInput(format!(
            "Spotify {field_name} must use https://"
        )));
    }
    if parsed.host().is_none() {
        return Err(ProviderError::InvalidInput(format!(
            "Spotify {field_name} must include a host"
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(format!(
            "Spotify {field_name} must not contain embedded credentials"
        )));
    }
    if parsed.fragment().is_some() {
        return Err(ProviderError::InvalidInput(format!(
            "Spotify {field_name} must not contain a URL fragment"
        )));
    }
    Ok(parsed)
}

#[cfg(feature = "spotify-standalone")]
fn parse_offset_cursor(cursor: Option<&str>) -> Result<u32, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) if raw.trim().is_empty() => Ok(0),
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            ProviderError::InvalidInput(
                "Spotify pagination cursor must be a non-negative integer offset".to_string(),
            )
        }),
    }
}

#[cfg(feature = "spotify-standalone")]
fn append_optional_device_id(url: &mut Url, device_id: Option<&str>) -> Result<(), ProviderError> {
    if let Some(raw) = device_id {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ProviderError::InvalidInput(
                "Spotify Connect device_id must not be empty when specified".to_string(),
            ));
        }
        url.query_pairs_mut().append_pair("device_id", trimmed);
    }
    Ok(())
}

// ============================================================================
// SpotifyProvider Implementation
// ============================================================================

/// Default `multi-service` policy-gated Spotify provider (`not(feature = "spotify-standalone")`).
///
/// Refuses all streaming, playback, search, library, auth, and cross-service mixing operations
/// per ADR-003 and Spotify Developer Policy III.5 / III.7 / III.11, supporting only safe
/// external browser handoff via [`SpotifyProvider::open_external`].
#[cfg(not(feature = "spotify-standalone"))]
#[derive(Clone, Debug)]
pub struct SpotifyProvider {
    open_url: String,
}

/// Standalone Spotify provider (`feature = "spotify-standalone"`).
///
/// Operates exclusively via official Spotify Web API metadata & Spotify Connect remote control
/// (`PlaybackBackend::RemoteControl`), with PKCE OAuth 2.0, zero DRM bypass, zero audio caching
/// or DSP, zero multi-service mixing, and zero telemetry.
#[cfg(feature = "spotify-standalone")]
pub struct SpotifyProvider {
    state: RwLock<SpotifyStandaloneState>,
}

#[cfg(feature = "spotify-standalone")]
#[derive(Default)]
struct SpotifyStandaloneState {
    config: Option<SpotifyStandaloneConfig>,
    status: AccountStatus,
    active_device: Option<SpotifyConnectDevice>,
}

#[cfg(feature = "spotify-standalone")]
impl fmt::Debug for SpotifyProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.state.read();
        f.debug_struct("SpotifyProvider")
            .field("standalone_mode", &true)
            .field("configured", &guard.config.is_some())
            .field("status", &guard.status)
            .field("has_active_device", &guard.active_device.is_some())
            .finish()
    }
}

impl SpotifyProvider {
    /// Returns `true` if compiled with the isolated `spotify-standalone` Cargo feature.
    pub const fn is_standalone_mode() -> bool {
        cfg!(feature = "spotify-standalone")
    }

    /// Constructs the default [`SpotifyProvider`] for static registration in [`crate::ProviderRegistry`].
    pub fn new_default() -> Self {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            Self {
                open_url: OFFICIAL_OPEN_URL.to_string(),
            }
        }
        #[cfg(feature = "spotify-standalone")]
        {
            Self {
                state: RwLock::new(SpotifyStandaloneState {
                    config: None,
                    status: AccountStatus::Disconnected,
                    active_device: None,
                }),
            }
        }
    }

    /// Returns the official Spotify external web player base URL (`https://open.spotify.com/`).
    pub fn external_url(&self) -> &str {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            &self.open_url
        }
        #[cfg(feature = "spotify-standalone")]
        {
            OFFICIAL_OPEN_URL
        }
    }

    /// Returns whether telemetry is enabled for this provider (always `false`).
    pub fn telemetry_enabled(&self) -> bool {
        TELEMETRY_ENABLED
    }

    /// Produces a policy-compliant [`PlaybackSource::ExternalOnly`] handoff to
    /// `https://open.spotify.com/` (or a strictly validated Spotify track/album/playlist URL).
    ///
    /// Never mixes non-Spotify provider references and never initiates streaming or network calls.
    pub fn open_external(&self, track: Option<&TrackRef>) -> Result<PlaybackSource, ProviderError> {
        let url = match track {
            None => validate_spotify_external_url(self.external_url())?,
            Some(track_ref) => resolve_external_handoff_url(Some(track_ref))?,
        };
        Ok(PlaybackSource::ExternalOnly {
            url: url.into(),
            reason: EXTERNAL_HANDOFF_REASON.to_string(),
        })
    }

    /// Refuses OAuth authentication in default `multi-service` builds with an explicit ADR-003
    /// policy error citing Spotify Developer Policy III.5 / III.7 / III.11.
    #[cfg(not(feature = "spotify-standalone"))]
    pub fn begin_auth(&self) -> Result<Url, ProviderError> {
        Err(Self::policy_blocked_error())
    }

    #[cfg(not(feature = "spotify-standalone"))]
    fn policy_blocked_error() -> ProviderError {
        ProviderError::Blocked {
            reason: POLICY_BLOCKED_REASON.to_string(),
            adr_ref: ADR_REF.to_string(),
        }
    }

    /// Constructs a standalone [`SpotifyProvider`] backed by a validated [`SpotifyStandaloneConfig`].
    #[cfg(feature = "spotify-standalone")]
    pub fn from_standalone_config(config: SpotifyStandaloneConfig) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self {
            state: RwLock::new(SpotifyStandaloneState {
                config: Some(config),
                status: AccountStatus::Disconnected,
                active_device: None,
            }),
        })
    }

    /// Generates a fresh RFC 7636 PKCE S256 challenge and official Spotify authorization URL.
    #[cfg(feature = "spotify-standalone")]
    pub fn begin_pkce_auth(&self) -> Result<(PkceChallenge, Url), ProviderError> {
        let config = {
            let guard = self.state.read();
            guard.config.clone()
        }
        .ok_or_else(|| {
            ProviderError::InvalidInput(
                "Spotify standalone config must be set before starting PKCE auth".to_string(),
            )
        })?;

        let pkce = PkceChallenge::generate();
        let auth_url = config.build_pkce_auth_url(&pkce)?;
        Ok((pkce, auth_url))
    }

    /// Returns the official Spotify Web API metadata and Connect control boundary for this instance.
    #[cfg(feature = "spotify-standalone")]
    pub fn metadata_boundary(&self) -> Result<SpotifyMetadataBoundary, ProviderError> {
        let config = {
            let guard = self.state.read();
            guard.config.clone()
        }
        .ok_or_else(|| {
            ProviderError::InvalidInput(
                "Spotify standalone config must be set before building Web API requests"
                    .to_string(),
            )
        })?;
        SpotifyMetadataBoundary::new(config)
    }

    /// Sets or clears the active official Spotify Connect playback target device.
    #[cfg(feature = "spotify-standalone")]
    pub fn set_active_connect_device(&self, device: Option<SpotifyConnectDevice>) {
        self.state.write().active_device = device;
    }

    /// Returns the currently selected official Spotify Connect target device, if any.
    #[cfg(feature = "spotify-standalone")]
    pub fn active_connect_device(&self) -> Option<SpotifyConnectDevice> {
        self.state.read().active_device.clone()
    }

    /// Transitions the standalone provider to [`AccountStatus::Connected`] after a verified
    /// PKCE OAuth exchange for an authorized Spotify Premium account.
    #[cfg(feature = "spotify-standalone")]
    pub fn mark_authenticated(&self, display_name: impl Into<String>) -> Result<(), ProviderError> {
        let mut guard = self.state.write();
        if guard.config.is_none() {
            return Err(ProviderError::InvalidInput(
                "cannot authenticate Spotify provider without a validated SpotifyStandaloneConfig"
                    .to_string(),
            ));
        }
        let trimmed = display_name.into().trim().to_string();
        if trimmed.is_empty() {
            return Err(ProviderError::InvalidInput(
                "Spotify account display_name must not be empty".to_string(),
            ));
        }
        guard.status = AccountStatus::Connected {
            display_name: trimmed,
        };
        Ok(())
    }
}

impl Default for SpotifyProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

#[async_trait]
impl MusicProvider for SpotifyProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Spotify
    }

    fn capabilities(&self) -> CapabilitySet {
        #[cfg(not(feature = "spotify-standalone"))]
        {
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
                playback_backend: PlaybackBackend::ExternalLink,
            }
        }
        #[cfg(feature = "spotify-standalone")]
        {
            CapabilitySet {
                search: true,
                library: true,
                playlists: true,
                likes: false,
                playlist_mutations: false,
                seek: true,
                background_playback: false,
                quality_selection: false,
                offline_cache: false,
                dsp_allowed: false,
                playback_backend: PlaybackBackend::RemoteControl,
            }
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        #[cfg(not(feature = "spotify-standalone"))]
        let notes = "Policy-blocked in multi-service builds per ADR-003 and Spotify Developer \
            Policy III.5 (no multi-service integration), III.7 (no audio mixing/overlap or DSP), \
            and III.11 (no core UX replication without written approval). External browser handoff \
            to https://open.spotify.com/ only; zero telemetry."
            .to_string();

        #[cfg(feature = "spotify-standalone")]
        let notes = "Standalone-only Spotify profile (ADR-003): official Spotify Web API and \
            Spotify Connect remote control only (PlaybackBackend::RemoteControl). Prohibits \
            multi-service mixing (Policy III.5), audio overlap/DSP (Policy III.7), audio caching, \
            DRM bypass, and telemetry. Requires Spotify Developer approval and Policy III.11 \
            independent-value clearance prior to public release."
            .to_string();

        PolicyGate {
            provider: ProviderId::Spotify,
            status: PolicyStatus::RequiresApproval,
            allows_multi_service_search: false,
            allows_multi_service_queue: false,
            allows_audio_cache: false,
            allows_dsp_pipeline: false,
            requires_attribution: true,
            requires_written_approval: true,
            adr_ref: ADR_REF.to_string(),
            notes,
        }
    }

    fn account_status(&self) -> AccountStatus {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            AccountStatus::Blocked {
                reason: POLICY_BLOCKED_REASON.to_string(),
                adr_ref: ADR_REF.to_string(),
            }
        }
        #[cfg(feature = "spotify-standalone")]
        {
            self.state.read().status.clone()
        }
    }

    async fn search(
        &self,
        _query: &str,
        _page: PageRequest,
    ) -> Result<SearchResult, ProviderError> {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            Err(Self::policy_blocked_error())
        }
        #[cfg(feature = "spotify-standalone")]
        {
            if !matches!(self.state.read().status, AccountStatus::Connected { .. }) {
                return Err(ProviderError::Unauthorized);
            }
            Err(ProviderError::Unsupported(
                "live Spotify Web API transport requires an authorized PKCE session executor"
                    .to_string(),
            ))
        }
    }

    async fn library_tracks(&self, _page: PageRequest) -> Result<Page<Track>, ProviderError> {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            Err(Self::policy_blocked_error())
        }
        #[cfg(feature = "spotify-standalone")]
        {
            if !matches!(self.state.read().status, AccountStatus::Connected { .. }) {
                return Err(ProviderError::Unauthorized);
            }
            Err(ProviderError::Unsupported(
                "live Spotify Web API transport requires an authorized PKCE session executor"
                    .to_string(),
            ))
        }
    }

    async fn playlists(&self, _page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            Err(Self::policy_blocked_error())
        }
        #[cfg(feature = "spotify-standalone")]
        {
            if !matches!(self.state.read().status, AccountStatus::Connected { .. }) {
                return Err(ProviderError::Unauthorized);
            }
            Err(ProviderError::Unsupported(
                "live Spotify Web API transport requires an authorized PKCE session executor"
                    .to_string(),
            ))
        }
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        #[cfg(not(feature = "spotify-standalone"))]
        {
            let _ = track;
            Err(Self::policy_blocked_error())
        }
        #[cfg(feature = "spotify-standalone")]
        {
            if track.provider != ProviderId::Spotify {
                return Err(ProviderError::InvalidInput(format!(
                    "refusing cross-provider playback: track belongs to {}, expected spotify",
                    track.provider
                )));
            }
            // Validate track identifier without ever constructing raw stream URLs.
            let _ = resolve_external_handoff_url(Some(track))?;

            let guard = self.state.read();
            if !matches!(guard.status, AccountStatus::Connected { .. }) {
                return Err(ProviderError::Unauthorized);
            }

            let Some(ref device) = guard.active_device else {
                return Err(ProviderError::Unsupported(
                    "no active Spotify Connect device available; open an official Spotify client \
                     to receive Connect playback"
                        .to_string(),
                ));
            };

            if device.is_restricted {
                return Err(ProviderError::Forbidden);
            }

            Ok(PlaybackSource::RemoteDevice {
                provider: ProviderId::Spotify,
                device_id: device.id.clone(),
                device_name: device.name.clone(),
            })
        }
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        #[cfg(feature = "spotify-standalone")]
        {
            let mut guard = self.state.write();
            guard.active_device = None;
            guard.status = AccountStatus::Disconnected;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use nmp_core::{AccountId, MultiServicePolicy};

    use super::*;

    #[test]
    fn telemetry_is_structurally_disabled_and_urls_are_official() {
        let provider = SpotifyProvider::new_default();
        assert!(!provider.telemetry_enabled());
        assert_eq!(provider.external_url(), "https://open.spotify.com/");
        assert_eq!(OFFICIAL_API_BASE_URL, "https://api.spotify.com/v1");
        assert_eq!(OFFICIAL_AUTH_URL, "https://accounts.spotify.com/authorize");
        assert_eq!(OFFICIAL_TOKEN_URL, "https://accounts.spotify.com/api/token");
    }

    #[test]
    fn capability_descriptor_and_policy_gate_are_honest() {
        let provider = SpotifyProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Spotify);
        assert_eq!(provider.external_url(), OFFICIAL_OPEN_URL);

        let caps = provider.capabilities();
        assert_ne!(
            caps.playback_backend,
            PlaybackBackend::NativeAuthorized,
            "Spotify must never claim NativeAuthorized playback"
        );
        assert!(!caps.dsp_allowed);
        assert!(!caps.offline_cache);
        assert!(!caps.background_playback);
        assert!(!caps.quality_selection);

        let gate = provider.policy_gate();
        assert_eq!(gate.provider, ProviderId::Spotify);
        assert_eq!(gate.status, PolicyStatus::RequiresApproval);
        assert_eq!(gate.adr_ref, ADR_REF);
        assert!(!gate.allows_multi_service_search);
        assert!(!gate.allows_multi_service_queue);
        assert!(!gate.allows_audio_cache);
        assert!(!gate.allows_dsp_pipeline);
        assert!(gate.requires_attribution);
        assert!(gate.requires_written_approval);

        // Multi-service mixing and DSP must always be rejected.
        let local_gate = PolicyGate::default_for(ProviderId::Local);
        assert!(!MultiServicePolicy::can_combine_queue(&local_gate, &gate));
        assert!(!MultiServicePolicy::can_combine_queue(&gate, &local_gate));
        assert!(!MultiServicePolicy::can_combine_search(&[
            &local_gate,
            &gate
        ]));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            caps.playback_backend
        ));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &gate,
            PlaybackBackend::NativeAuthorized
        ));
    }

    #[test]
    fn external_url_handoff_validates_strictly_and_blocks_cross_provider_mixing() {
        let provider = SpotifyProvider::new_default();

        // Default handoff opens https://open.spotify.com/
        let home = provider
            .open_external(None)
            .expect("default external handoff should succeed");
        match home {
            PlaybackSource::ExternalOnly { url, reason } => {
                assert_eq!(url, OFFICIAL_OPEN_URL);
                assert!(reason.contains("ADR-003"));
                assert!(reason.contains("III.5"));
            }
            other => panic!("expected ExternalOnly, got {other:?}"),
        }

        // Base62 track ID handoff
        let id_ref = TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("acct"),
            "4cOdK2wGLETKBW3PvgPWqT",
        );
        match provider
            .open_external(Some(&id_ref))
            .expect("valid track ID handoff")
        {
            PlaybackSource::ExternalOnly { url, .. } => {
                assert_eq!(url, "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT");
            }
            other => panic!("expected ExternalOnly, got {other:?}"),
        }

        // Canonical Spotify URI handoff
        let uri_ref = TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("acct"),
            "spotify:album:1DFixLWuPkv3KT3TnV35m3",
        );
        match provider
            .open_external(Some(&uri_ref))
            .expect("valid Spotify URI handoff")
        {
            PlaybackSource::ExternalOnly { url, .. } => {
                assert_eq!(url, "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3");
            }
            other => panic!("expected ExternalOnly, got {other:?}"),
        }

        // Direct validated HTTPS open.spotify.com URL
        let direct_url_ref = TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("acct"),
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
        );
        assert!(matches!(
            provider.open_external(Some(&direct_url_ref)),
            Ok(PlaybackSource::ExternalOnly { ref url, .. })
                if url == "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"
        ));

        // Cross-provider TrackRef must be rejected
        let local_ref = TrackRef::local("track-1");
        assert!(matches!(
            provider.open_external(Some(&local_ref)),
            Err(ProviderError::InvalidInput(_))
        ));

        // Spoofed/insecure URLs must be rejected
        let invalid_urls = [
            "http://open.spotify.com/track/123",
            "https://open.spotify.com.evil.org/track/123",
            "https://user:pass@open.spotify.com/track/123",
            "https://evil.example.com/track/123",
            "javascript:alert(1)",
            "file:///etc/passwd",
        ];
        for bad in invalid_urls {
            assert!(
                matches!(
                    validate_spotify_external_url(bad),
                    Err(ProviderError::InvalidInput(_))
                ),
                "expected invalid Spotify URL to be rejected: {bad}"
            );
        }
    }

    #[cfg(not(feature = "spotify-standalone"))]
    #[tokio::test]
    async fn default_multi_service_build_refuses_all_live_operations_with_adr003_error() {
        let provider = SpotifyProvider::new_default();
        assert!(!SpotifyProvider::is_standalone_mode());

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::ExternalLink);
        assert!(!caps.search);
        assert!(!caps.library);
        assert!(!caps.playlists);
        assert!(!caps.seek);

        match provider.account_status() {
            AccountStatus::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("ADR-003"));
                assert!(reason.contains("III.5"));
                assert!(reason.contains("III.7"));
                assert!(reason.contains("III.11"));
            }
            other => panic!("expected AccountStatus::Blocked, got {other:?}"),
        }

        let assert_policy_blocked = |err: ProviderError| match err {
            ProviderError::Blocked { reason, adr_ref } => {
                assert_eq!(adr_ref, ADR_REF);
                assert!(reason.contains("ADR-003"));
                assert!(reason.contains("III.5"));
                assert!(reason.contains("III.7"));
                assert!(reason.contains("III.11"));
            }
            other => panic!("expected ProviderError::Blocked, got {other:?}"),
        };

        assert_policy_blocked(
            provider
                .begin_auth()
                .expect_err("begin_auth must fail closed in multi-service mode"),
        );
        assert_policy_blocked(
            provider
                .search("ambient", PageRequest::default())
                .await
                .expect_err("search must fail closed in multi-service mode"),
        );
        assert_policy_blocked(
            provider
                .library_tracks(PageRequest::default())
                .await
                .expect_err("library_tracks must fail closed in multi-service mode"),
        );
        assert_policy_blocked(
            provider
                .playlists(PageRequest::default())
                .await
                .expect_err("playlists must fail closed in multi-service mode"),
        );

        let track_ref = TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("acct"),
            "4cOdK2wGLETKBW3PvgPWqT",
        );
        assert_policy_blocked(
            provider
                .resolve_playback(&track_ref)
                .await
                .expect_err("resolve_playback must fail closed in multi-service mode"),
        );

        assert!(provider.disconnect().await.is_ok());
    }

    #[cfg(feature = "spotify-standalone")]
    #[tokio::test]
    async fn standalone_mode_exposes_pkce_and_connect_boundary_without_drm_bypass() {
        use nmp_auth::verify_code_challenge;
        use std::collections::HashMap;

        assert!(SpotifyProvider::is_standalone_mode());

        // Rejects localhost redirect URI (Spotify Nov 2025 loopback rule)
        assert!(matches!(
            SpotifyStandaloneConfig::new("demo-client-id", "http://localhost:43821/callback"),
            Err(ProviderError::InvalidInput(_))
        ));

        let config = SpotifyStandaloneConfig::new(
            "demo-standalone-client-id",
            "http://127.0.0.1:43821/callback",
        )
        .expect("valid standalone config");

        let provider =
            SpotifyProvider::from_standalone_config(config.clone()).expect("standalone provider");
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert_eq!(
            provider.capabilities().playback_backend,
            PlaybackBackend::RemoteControl
        );

        // PKCE S256 auth URL builder
        let (pkce, auth_url) = provider.begin_pkce_auth().expect("PKCE auth URL");
        assert_eq!(auth_url.scheme(), "https");
        assert_eq!(auth_url.host_str(), Some("accounts.spotify.com"));
        assert!(verify_code_challenge(
            pkce.verifier.expose_secret(),
            &pkce.challenge
        ));
        let params: HashMap<String, String> = auth_url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert!(!params.contains_key("client_secret"));
        assert!(!params.contains_key("code_verifier"));

        let callback = format!(
            "http://127.0.0.1:43821/callback?code=spotify_auth_code&state={}",
            pkce.state
        );
        let code = config
            .verify_callback(&pkce.state, &callback)
            .expect("valid PKCE callback");
        assert_eq!(code, "spotify_auth_code");

        // Metadata & Connect control boundary
        let boundary = provider.metadata_boundary().expect("metadata boundary");
        let search_req = boundary
            .search_request("miles davis", &PageRequest::new(10))
            .expect("search request");
        assert_eq!(search_req.method, "GET");
        assert!(search_req
            .url
            .starts_with("https://api.spotify.com/v1/search?"));

        let play_req = boundary
            .connect_command_request(&SpotifyConnectCommand::PlayTrack {
                spotify_uri: "spotify:track:4cOdK2wGLETKBW3PvgPWqT".to_string(),
                device_id: Some("dev-1".to_string()),
            })
            .expect("Connect PlayTrack request");
        assert_eq!(play_req.method, "PUT");
        assert_eq!(
            play_req.url,
            "https://api.spotify.com/v1/me/player/play?device_id=dev-1"
        );

        // Unauthenticated playback fails closed with Unauthorized
        let track_ref = TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("acct"),
            "4cOdK2wGLETKBW3PvgPWqT",
        );
        assert_eq!(
            provider.resolve_playback(&track_ref).await,
            Err(ProviderError::Unauthorized)
        );

        // Authenticated without Connect device fails with clear Unsupported guidance
        provider
            .mark_authenticated("Listener CH")
            .expect("mark authenticated");
        assert!(matches!(
            provider.resolve_playback(&track_ref).await,
            Err(ProviderError::Unsupported(_))
        ));

        // With active Connect device, resolves strictly to PlaybackSource::RemoteDevice
        provider.set_active_connect_device(Some(SpotifyConnectDevice {
            id: "connect-dev-1".to_string(),
            name: "Living Room Speaker".to_string(),
            device_type: "Speaker".to_string(),
            is_active: true,
            is_restricted: false,
            volume_percent: Some(65),
        }));
        let resolved = provider
            .resolve_playback(&track_ref)
            .await
            .expect("Connect device playback resolution");
        assert_eq!(
            resolved,
            PlaybackSource::RemoteDevice {
                provider: ProviderId::Spotify,
                device_id: "connect-dev-1".to_string(),
                device_name: "Living Room Speaker".to_string(),
            }
        );

        // Disconnect clears device and resets status
        provider.disconnect().await.expect("disconnect");
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert!(provider.active_connect_device().is_none());
    }
}
