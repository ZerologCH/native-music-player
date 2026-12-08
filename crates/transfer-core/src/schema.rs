//! Canonical versioned schema for ZeroLog Music Import & Export.
//!
//! # Data Minimization Guarantee
//! This schema intentionally models ONLY minimal music-library transfer metadata:
//! track title, artists, album, duration, ISRC, provider identifier/canonical URL,
//! playlist name/description/privacy, and occurrence ordering.
//!
//! It strictly EXCLUDES OAuth tokens, refresh tokens, session cookies, user profile
//! PII, cover-art binaries, and audio/video stream URLs or payloads.

use std::fmt;

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::TransferError;

/// Current canonical schema version produced by ZeroLog Music exports.
pub const CURRENT_SCHEMA_VERSION: &str = "1.0";

/// Supported major schema version for forward-compatible reads (`1.x`).
pub const SUPPORTED_MAJOR_VERSION: u32 = 1;

/// Maximum length of a single text metadata field to prevent pathological payloads.
pub const MAX_FIELD_LEN: usize = 4_096;

/// Substrings that indicate accidentally leaked credentials, cookies, or binary data URIs.
const FORBIDDEN_SECRET_PATTERNS: &[&str] = &[
    "bearer ",
    "ya29.",
    "sapisid=",
    "__secure-3papisid",
    "__secure-1psid",
    "hsid=",
    "ssid=",
    "sp_dc=",
    "sp_key=",
    "access_token",
    "refresh_token",
    "client_secret",
    "data:image/",
    "data:audio/",
    "data:video/",
    "data:application/octet-stream",
];

/// Identifies the source or destination provider/format in a transfer record.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Spotify,
    YouTubeMusic,
    YouTube,
    AppleMusic,
    Tidal,
    Deezer,
    Local,
    GoogleTakeout,
    JsonFile,
    CsvFile,
    M3uFile,
    Custom(String),
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spotify => f.write_str("spotify"),
            Self::YouTubeMusic => f.write_str("youtube_music"),
            Self::YouTube => f.write_str("youtube"),
            Self::AppleMusic => f.write_str("apple_music"),
            Self::Tidal => f.write_str("tidal"),
            Self::Deezer => f.write_str("deezer"),
            Self::Local => f.write_str("local"),
            Self::GoogleTakeout => f.write_str("google_takeout"),
            Self::JsonFile => f.write_str("json_file"),
            Self::CsvFile => f.write_str("csv_file"),
            Self::M3uFile => f.write_str("m3u_file"),
            Self::Custom(name) => f.write_str(name),
        }
    }
}

impl ProviderKind {
    /// Returns the canonical lowercase slug for this provider without allocating.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Spotify => "spotify",
            Self::YouTubeMusic => "youtube_music",
            Self::YouTube => "youtube",
            Self::AppleMusic => "apple_music",
            Self::Tidal => "tidal",
            Self::Deezer => "deezer",
            Self::Local => "local",
            Self::GoogleTakeout => "google_takeout",
            Self::JsonFile => "json_file",
            Self::CsvFile => "csv_file",
            Self::M3uFile => "m3u_file",
            Self::Custom(name) => name.as_str(),
        }
    }

    /// Parses a provider slug string (case-insensitive) into a [`ProviderKind`].
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "spotify" => Self::Spotify,
            "youtube_music" | "youtubemusic" | "ytm" => Self::YouTubeMusic,
            "youtube" | "yt" => Self::YouTube,
            "apple_music" | "applemusic" | "apple" => Self::AppleMusic,
            "tidal" => Self::Tidal,
            "deezer" => Self::Deezer,
            "local" => Self::Local,
            "google_takeout" | "takeout" => Self::GoogleTakeout,
            "json" | "json_file" => Self::JsonFile,
            "csv" | "csv_file" => Self::CsvFile,
            "m3u" | "m3u8" | "m3u_file" => Self::M3uFile,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// Origin provenance metadata for a [`LibraryExport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSource {
    pub provider: ProviderKind,
    /// Human-readable export method (e.g., `"official_api"`, `"google_takeout"`, `"csv_import"`).
    pub export_method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl ExportSource {
    pub fn new(provider: ProviderKind, export_method: impl Into<String>) -> Self {
        Self {
            provider,
            export_method: export_method.into(),
            app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            notes: None,
        }
    }
}

/// Official provider reference for a track, playlist, or album.
///
/// Strictly metadata/identifier only — never holds signed/temporary media stream URLs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderTrackRef {
    pub provider: ProviderKind,
    /// Provider-native opaque identifier (e.g. Spotify base62 ID or YouTube 11-char video ID).
    pub id: String,
    /// Optional provider URI (e.g. `spotify:track:...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Optional official public web URL (e.g. `https://open.spotify.com/track/...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_url: Option<String>,
}

impl ProviderTrackRef {
    pub fn new(provider: ProviderKind, id: impl Into<String>) -> Self {
        Self {
            provider,
            id: id.into(),
            uri: None,
            canonical_url: None,
        }
    }

    pub fn with_uri(mut self, uri: impl Into<String>) -> Self {
        self.uri = Some(uri.into());
        self
    }

    pub fn with_canonical_url(mut self, url: impl Into<String>) -> Self {
        self.canonical_url = Some(url.into());
        self
    }
}

/// Minimal permitted track metadata record in a transfer payload.
///
/// Repeated tracks within a playlist are preserved verbatim via distinct
/// [`TransferTrack::occurrence_index`] values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferTrack {
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_ref: Option<ProviderTrackRef>,
    /// 0-based position/occurrence index inside its container, preserving duplicates and order.
    #[serde(default)]
    pub occurrence_index: usize,
}

impl TransferTrack {
    pub fn new(title: impl Into<String>, artists: Vec<String>) -> Self {
        Self {
            title: title.into(),
            artists,
            album: None,
            duration_ms: None,
            isrc: None,
            provider_ref: None,
            occurrence_index: 0,
        }
    }

    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = Some(album.into());
        self
    }

    pub fn with_duration_ms(mut self, duration_ms: u64) -> Self {
        self.duration_ms = Some(duration_ms);
        self
    }

    pub fn with_isrc(mut self, isrc: impl Into<String>) -> Self {
        self.isrc = Some(isrc.into());
        self
    }

    pub fn with_provider_ref(mut self, provider_ref: ProviderTrackRef) -> Self {
        self.provider_ref = Some(provider_ref);
        self
    }

    pub fn with_occurrence_index(mut self, idx: usize) -> Self {
        self.occurrence_index = idx;
        self
    }

    /// Returns the first non-empty artist name, if any.
    pub fn primary_artist(&self) -> Option<&str> {
        self.artists
            .iter()
            .map(String::as_str)
            .find(|a| !a.trim().is_empty())
    }

    /// Returns a normalized uppercase 12-character alphanumeric ISRC if present and well-formed.
    pub fn normalized_isrc(&self) -> Option<String> {
        let raw = self.isrc.as_deref()?;
        normalize_isrc(raw)
    }

    /// Computes a deterministic SHA-256 fingerprint of this track's minimal metadata
    /// (excluding `occurrence_index` so identical tracks share a content fingerprint).
    pub fn content_fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.title.trim().to_lowercase().as_bytes());
        hasher.update(b"\x1f");
        for artist in &self.artists {
            hasher.update(artist.trim().to_lowercase().as_bytes());
            hasher.update(b"\x1e");
        }
        hasher.update(b"\x1f");
        if let Some(album) = &self.album {
            hasher.update(album.trim().to_lowercase().as_bytes());
        }
        hasher.update(b"\x1f");
        if let Some(dur) = self.duration_ms {
            hasher.update(dur.to_le_bytes());
        }
        hasher.update(b"\x1f");
        if let Some(isrc) = self.normalized_isrc() {
            hasher.update(isrc.as_bytes());
        }
        hasher.update(b"\x1f");
        if let Some(pref) = &self.provider_ref {
            hasher.update(pref.provider.to_string().as_bytes());
            hasher.update(b":");
            hasher.update(pref.id.as_bytes());
        }
        let digest = hasher.finalize();
        hex_encode(&digest[..16])
    }

    /// Validates field bounds, control characters, and secret-minimization rules.
    pub fn validate(&self) -> Result<(), TransferError> {
        validate_text_field(&self.title, "track.title", true)?;
        for artist in &self.artists {
            validate_text_field(artist, "track.artist", true)?;
        }
        if let Some(album) = &self.album {
            validate_text_field(album, "track.album", true)?;
        }
        if let Some(isrc) = &self.isrc {
            validate_text_field(isrc, "track.isrc", true)?;
        }
        if let Some(pref) = &self.provider_ref {
            validate_provider_ref(pref)?;
        }
        Ok(())
    }
}

/// Minimal playlist metadata and ordered track list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferPlaylist {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Original visibility hint; destination writes still default to private.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_public: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_ref: Option<ProviderTrackRef>,
    #[serde(default)]
    pub tracks: Vec<TransferTrack>,
}

impl TransferPlaylist {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: None,
            name: name.into(),
            description: None,
            is_public: Some(false),
            provider_ref: None,
            tracks: Vec::new(),
        }
    }

    pub fn with_tracks(mut self, tracks: Vec<TransferTrack>) -> Self {
        self.tracks = tracks;
        self.reindex_occurrences();
        self
    }

    /// Assigns sequential 0-based `occurrence_index` values preserving order and duplicates.
    pub fn reindex_occurrences(&mut self) {
        for (idx, track) in self.tracks.iter_mut().enumerate() {
            track.occurrence_index = idx;
        }
    }

    pub fn validate(&self) -> Result<(), TransferError> {
        validate_text_field(&self.name, "playlist.name", true)?;
        if let Some(id) = &self.id {
            validate_text_field(id, "playlist.id", true)?;
        }
        if let Some(desc) = &self.description {
            validate_text_field(desc, "playlist.description", true)?;
        }
        if let Some(pref) = &self.provider_ref {
            validate_provider_ref(pref)?;
        }
        for track in &self.tracks {
            track.validate()?;
        }
        Ok(())
    }
}

/// Minimal saved album metadata record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferAlbum {
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_year: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_ref: Option<ProviderTrackRef>,
}

impl TransferAlbum {
    pub fn validate(&self) -> Result<(), TransferError> {
        validate_text_field(&self.title, "album.title", true)?;
        for artist in &self.artists {
            validate_text_field(artist, "album.artist", true)?;
        }
        if let Some(upc) = &self.upc {
            validate_text_field(upc, "album.upc", true)?;
        }
        if let Some(pref) = &self.provider_ref {
            validate_provider_ref(pref)?;
        }
        Ok(())
    }
}

/// Canonical versioned transfer document holding playlists, liked tracks, and saved albums.
///
/// Unknown fields on future minor versions (e.g. `1.1`) are intentionally tolerated on
/// deserialization for forward compatibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryExport {
    pub schema_version: String,
    pub exported_at: String,
    pub source: ExportSource,
    #[serde(default)]
    pub playlists: Vec<TransferPlaylist>,
    #[serde(default)]
    pub liked_tracks: Vec<TransferTrack>,
    #[serde(default)]
    pub albums: Vec<TransferAlbum>,
}

impl LibraryExport {
    /// Creates a new empty `LibraryExport` stamped with [`CURRENT_SCHEMA_VERSION`] and UTC now.
    pub fn new(source: ExportSource) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION.to_string(),
            exported_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            source,
            playlists: Vec::new(),
            liked_tracks: Vec::new(),
            albums: Vec::new(),
        }
    }

    /// Re-indexes `occurrence_index` sequentially inside every playlist and `liked_tracks`.
    pub fn reindex_occurrences(&mut self) {
        for playlist in &mut self.playlists {
            playlist.reindex_occurrences();
        }
        for (idx, track) in self.liked_tracks.iter_mut().enumerate() {
            track.occurrence_index = idx;
        }
    }

    /// Returns total number of track occurrences across all playlists and liked tracks.
    pub fn total_track_count(&self) -> usize {
        let playlist_tracks: usize = self.playlists.iter().map(|p| p.tracks.len()).sum();
        playlist_tracks + self.liked_tracks.len()
    }

    /// Validates that `schema_version` has a supported major version (`1.x`).
    pub fn validate_schema_version(&self) -> Result<(), TransferError> {
        let trimmed = self.schema_version.trim();
        let major_str = trimmed.split('.').next().unwrap_or("");
        let major = major_str.parse::<u32>().map_err(|_| {
            TransferError::UnsupportedSchemaVersion {
                found: self.schema_version.clone(),
                supported_major: SUPPORTED_MAJOR_VERSION,
            }
        })?;
        if major != SUPPORTED_MAJOR_VERSION {
            return Err(TransferError::UnsupportedSchemaVersion {
                found: self.schema_version.clone(),
                supported_major: SUPPORTED_MAJOR_VERSION,
            });
        }
        Ok(())
    }

    /// Validates schema version, field integrity, and strict zero-secret data minimization.
    pub fn validate(&self) -> Result<(), TransferError> {
        self.validate_schema_version()?;
        validate_text_field(&self.exported_at, "exported_at", true)?;
        validate_text_field(&self.source.export_method, "source.export_method", true)?;
        if let Some(v) = &self.source.app_version {
            validate_text_field(v, "source.app_version", true)?;
        }
        if let Some(notes) = &self.source.notes {
            validate_text_field(notes, "source.notes", true)?;
        }
        for playlist in &self.playlists {
            playlist.validate()?;
        }
        for track in &self.liked_tracks {
            track.validate()?;
        }
        for album in &self.albums {
            album.validate()?;
        }
        Ok(())
    }
}

/// Normalizes an ISRC string (stripping dashes/whitespace, uppercasing, checking 12 alnum chars).
pub fn normalize_isrc(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if cleaned.len() == 12 && cleaned.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(cleaned)
    } else {
        None
    }
}

/// Scans arbitrary text (such as a serialized JSON journal or metadata field) for forbidden
/// credential, cookie, or embedded media data URI patterns.
///
/// Uses a zero-allocation fast-path trigger check so validating 100,000+ track records
/// stays well within millisecond budgets even in unoptimized builds.
pub fn assert_no_secrets_in_text(text: &str, context: &str) -> Result<(), TransferError> {
    let bytes = text.as_bytes();
    if bytes.len() < 5 {
        return Ok(());
    }

    let mut has_eq = false;
    let mut has_underscore = false;
    let mut has_colon = false;
    let mut has_dot = false;
    let mut has_b = false;
    let mut has_y = false;

    for &b in bytes {
        match b {
            b'=' => has_eq = true,
            b'_' => has_underscore = true,
            b':' => has_colon = true,
            b'.' => has_dot = true,
            b'b' | b'B' => has_b = true,
            b'y' | b'Y' => has_y = true,
            _ => {}
        }
    }

    if !has_eq && !has_underscore && !has_colon && !has_dot && !has_b {
        return Ok(());
    }

    if has_b && contains_ascii_ci(bytes, b"bearer ") {
        return Err(TransferError::SecretLeakDetected(format!(
            "forbidden pattern 'bearer ' found in {context}"
        )));
    }
    if has_dot && has_y && contains_ascii_ci(bytes, b"ya29.") {
        return Err(TransferError::SecretLeakDetected(format!(
            "forbidden pattern 'ya29.' found in {context}"
        )));
    }
    if has_eq {
        for pat in ["sapisid=", "hsid=", "ssid=", "sp_dc=", "sp_key="] {
            if contains_ascii_ci(bytes, pat.as_bytes()) {
                return Err(TransferError::SecretLeakDetected(format!(
                    "forbidden pattern '{pat}' found in {context}"
                )));
            }
        }
    }
    if has_underscore {
        for pat in [
            "__secure-3papisid",
            "__secure-1psid",
            "access_token",
            "refresh_token",
            "client_secret",
        ] {
            if contains_ascii_ci(bytes, pat.as_bytes()) {
                return Err(TransferError::SecretLeakDetected(format!(
                    "forbidden pattern '{pat}' found in {context}"
                )));
            }
        }
    }
    if has_colon && contains_ascii_ci(bytes, b"data:") {
        for pat in [
            "data:image/",
            "data:audio/",
            "data:video/",
            "data:application/octet-stream",
        ] {
            if contains_ascii_ci(bytes, pat.as_bytes()) {
                return Err(TransferError::SecretLeakDetected(format!(
                    "forbidden pattern '{pat}' found in {context}"
                )));
            }
        }
    }

    // Keep FORBIDDEN_SECRET_PATTERNS referenced in debug assertions to prevent drift.
    debug_assert_eq!(FORBIDDEN_SECRET_PATTERNS.len(), 16);
    Ok(())
}

#[inline]
fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let nlen = needle_lower.len();
    if nlen == 0 || haystack.len() < nlen {
        return false;
    }
    let first = needle_lower[0];
    let limit = haystack.len() - nlen;
    let mut i = 0;
    while i <= limit {
        if haystack[i].to_ascii_lowercase() == first {
            let mut matched = true;
            let mut j = 1;
            while j < nlen {
                if haystack[i + j].to_ascii_lowercase() != needle_lower[j] {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn validate_text_field(value: &str, field: &str, allow_newlines: bool) -> Result<(), TransferError> {
    if value.len() > MAX_FIELD_LEN {
        return Err(TransferError::Validation(format!(
            "{field} exceeds maximum length of {MAX_FIELD_LEN} bytes"
        )));
    }
    for b in value.bytes() {
        let disallowed_ctrl = if allow_newlines {
            b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t'
        } else {
            b < 0x20
        };
        if disallowed_ctrl || b == 0x7f {
            return Err(TransferError::Validation(format!(
                "{field} contains prohibited control character 0x{b:02x}"
            )));
        }
    }
    assert_no_secrets_in_text(value, field)
}

fn validate_provider_ref(pref: &ProviderTrackRef) -> Result<(), TransferError> {
    if pref.id.trim().is_empty() {
        return Err(TransferError::Validation(
            "provider_ref.id must not be empty".to_string(),
        ));
    }
    validate_text_field(&pref.id, "provider_ref.id", false)?;
    if let Some(uri) = &pref.uri {
        validate_text_field(uri, "provider_ref.uri", false)?;
    }
    if let Some(url) = &pref.canonical_url {
        validate_text_field(url, "provider_ref.canonical_url", false)?;
        let bytes = url.as_bytes();
        if contains_ascii_ci(bytes, b"googlevideo.com") || contains_ascii_ci(bytes, b"audio-ak") {
            return Err(TransferError::Validation(
                "provider_ref.canonical_url must never contain protected media stream URLs"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_roundtrip_and_version_validation() {
        let mut export = LibraryExport::new(ExportSource::new(
            ProviderKind::Spotify,
            "official_api",
        ));
        let mut pl = TransferPlaylist::new("Favorites");
        pl.tracks.push(
            TransferTrack::new("Track A", vec!["Artist 1".into()])
                .with_isrc("us-rc1-76-07839")
                .with_duration_ms(210_000)
                .with_occurrence_index(0),
        );
        // Repeated track preserved with distinct occurrence_index
        pl.tracks.push(
            TransferTrack::new("Track A", vec!["Artist 1".into()])
                .with_isrc("us-rc1-76-07839")
                .with_duration_ms(210_000)
                .with_occurrence_index(1),
        );
        export.playlists.push(pl);
        export.validate().expect("valid export");

        assert_eq!(export.total_track_count(), 2);
        assert_eq!(
            export.playlists[0].tracks[0].normalized_isrc().as_deref(),
            Some("USRC17607839")
        );
        assert_eq!(
            export.playlists[0].tracks[0].content_fingerprint(),
            export.playlists[0].tracks[1].content_fingerprint()
        );
        assert_ne!(
            export.playlists[0].tracks[0].occurrence_index,
            export.playlists[0].tracks[1].occurrence_index
        );

        let json = serde_json::to_string(&export).unwrap();
        let parsed: LibraryExport = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, export);
    }

    #[test]
    fn rejects_unsupported_major_version_and_secret_leaks() {
        let mut export = LibraryExport::new(ExportSource::new(ProviderKind::Local, "test"));
        export.schema_version = "2.0".to_string();
        assert!(matches!(
            export.validate(),
            Err(TransferError::UnsupportedSchemaVersion {
                supported_major: 1,
                ..
            })
        ));

        let mut leaky = LibraryExport::new(ExportSource::new(ProviderKind::Spotify, "test"));
        leaky.playlists.push(TransferPlaylist {
            id: None,
            name: "Bearer super_secret_token".to_string(),
            description: None,
            is_public: Some(false),
            provider_ref: None,
            tracks: vec![],
        });
        assert!(matches!(
            leaky.validate(),
            Err(TransferError::SecretLeakDetected(_))
        ));
    }

    #[test]
    fn forward_compatible_minor_version_and_unknown_fields() {
        let raw = r#"{
            "schema_version": "1.3",
            "exported_at": "2026-02-20T12:00:00Z",
            "source": {
                "provider": "spotify",
                "export_method": "official_api",
                "future_source_flag": true
            },
            "playlists": [],
            "liked_tracks": [],
            "albums": [],
            "future_top_level_field": { "nested": 42 }
        }"#;
        let parsed: LibraryExport = serde_json::from_str(raw).unwrap();
        assert!(parsed.validate().is_ok());
    }
}
