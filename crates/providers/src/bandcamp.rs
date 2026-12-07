//! Honest Bandcamp provider adapter (`BandcampProvider`).
//!
//! Per `docs/adr/ADR-004-bandcamp-external.md`, Bandcamp does not expose a public
//! streaming API for third-party players. This provider strictly honors that boundary:
//! - User-owned DRM-free Bandcamp audio purchases stored locally on disk resolve to
//!   [`PlaybackSource::NativeFile`].
//! - Bandcamp catalog/web items strictly validate `https://*.bandcamp.com/...` URLs
//!   and resolve exclusively to [`PlaybackSource::ExternalOnly`] for safe browser handoff.
//! - This provider **never** scrapes Bandcamp web pages and **never** claims full
//!   streaming API playback.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path};

use async_trait::async_trait;
use nmp_core::{
    AccountId, AccountStatus, ArtworkRef, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist,
    PolicyGate, ProviderId, Track, TrackRef,
};
use parking_lot::RwLock;
use url::{Host, Url};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Standard human-readable explanation returned with [`PlaybackSource::ExternalOnly`].
pub const BANDCAMP_EXTERNAL_ONLY_REASON: &str =
    "Bandcamp does not offer a public streaming API; open this release on Bandcamp in your browser or import your purchased DRM-free audio download.";

const BANDCAMP_CONNECTED_LABEL: &str = "Bandcamp (Local Purchases & External Links)";
const MAX_PAGE_LIMIT: u32 = 200;
const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "wav", "ogg", "opus", "m4a", "aac", "aiff", "aif", "alac",
];

/// Strictly validates that `raw` is an `https://` URL targeting `bandcamp.com` or
/// `*.bandcamp.com` without embedded credentials or control characters.
pub fn validate_bandcamp_url(raw: &str) -> Result<Url, ProviderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(ProviderError::InvalidInput(
            "bandcamp URL must be non-empty and free of control characters".to_string(),
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|_| {
        ProviderError::InvalidInput(
            "bandcamp URL must be a valid https://*.bandcamp.com URL".into(),
        )
    })?;

    if parsed.scheme() != "https" {
        return Err(ProviderError::InvalidInput(
            "bandcamp external URLs must strictly use https://".to_string(),
        ));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "bandcamp external URLs must not contain embedded credentials".to_string(),
        ));
    }

    let domain = match parsed.host() {
        Some(Host::Domain(d)) => d.trim_end_matches('.').to_ascii_lowercase(),
        _ => {
            return Err(ProviderError::InvalidInput(
                "bandcamp external URLs must use a domain host, not an IP address".to_string(),
            ));
        }
    };

    if !is_valid_bandcamp_domain(&domain) {
        return Err(ProviderError::InvalidInput(
            "bandcamp external URL host must be bandcamp.com or *.bandcamp.com".to_string(),
        ));
    }

    Ok(parsed)
}

fn is_valid_bandcamp_domain(domain: &str) -> bool {
    if domain == "bandcamp.com" {
        return true;
    }
    let Some(prefix) = domain.strip_suffix(".bandcamp.com") else {
        return false;
    };
    if prefix.is_empty() {
        return false;
    }
    prefix.split('.').all(is_valid_dns_label)
}

fn is_valid_dns_label(label: &str) -> bool {
    if label.is_empty() || label.len() > 63 {
        return false;
    }
    let bytes = label.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Validates a user-supplied path to a locally downloaded Bandcamp audio purchase.
///
/// Rejects empty paths, NUL bytes, parent directory traversal (`..`), and unsupported
/// non-audio file extensions.
pub fn validate_purchased_audio_path(path: &Path) -> Result<(String, String), ProviderError> {
    let raw = path.to_str().ok_or_else(|| {
        ProviderError::InvalidInput("bandcamp local audio path must be valid UTF-8".to_string())
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(ProviderError::InvalidInput(
            "bandcamp local audio path must be non-empty and free of NUL bytes".to_string(),
        ));
    }

    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(ProviderError::InvalidInput(
                "bandcamp local audio path must not contain parent traversal ('..')".to_string(),
            ));
        }
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| {
            ProviderError::InvalidInput(
                "bandcamp local audio file must have a recognized audio extension".to_string(),
            )
        })?;

    if !SUPPORTED_AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(ProviderError::InvalidInput(format!(
            "unsupported Bandcamp purchased audio file extension: .{ext}"
        )));
    }

    Ok((trimmed.to_string(), ext.to_ascii_uppercase()))
}

#[derive(Clone)]
enum BandcampEntry {
    PurchasedFile { track: Track, file_path: String },
    ExternalLink { track: Track, url: String },
}

impl BandcampEntry {
    fn track(&self) -> &Track {
        match self {
            BandcampEntry::PurchasedFile { track, .. } => track,
            BandcampEntry::ExternalLink { track, .. } => track,
        }
    }
}

#[derive(Default)]
struct BandcampState {
    entries: BTreeMap<String, BandcampEntry>,
    next_seq: u64,
    status: AccountStatus,
}

/// Honest Bandcamp [`MusicProvider`] supporting user-owned local purchased audio files
/// and strictly validated `https://*.bandcamp.com/...` external links.
pub struct BandcampProvider {
    state: RwLock<BandcampState>,
}

impl fmt::Debug for BandcampProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.state.read();
        f.debug_struct("BandcampProvider")
            .field("entry_count", &guard.entries.len())
            .field("status", &guard.status)
            .finish()
    }
}

impl BandcampProvider {
    /// Creates a new [`BandcampProvider`] in [`AccountStatus::Disconnected`] state.
    pub fn new_default() -> Self {
        Self {
            state: RwLock::new(BandcampState {
                entries: BTreeMap::new(),
                next_seq: 0,
                status: AccountStatus::Disconnected,
            }),
        }
    }

    /// Registers a user-owned locally downloaded Bandcamp audio purchase so it can be
    /// searched, listed, and played natively via [`PlaybackSource::NativeFile`].
    pub fn add_purchased_file(
        &self,
        file_path: impl AsRef<Path>,
        title: impl Into<String>,
        artist: impl Into<String>,
        album: impl Into<String>,
        duration_ms: u64,
        bandcamp_page_url: Option<&str>,
    ) -> Result<Track, ProviderError> {
        let (validated_path, codec) = validate_purchased_audio_path(file_path.as_ref())?;
        let external_url = match bandcamp_page_url {
            Some(url) => Some(validate_bandcamp_url(url)?.into()),
            None => None,
        };

        let title = title.into().trim().to_string();
        if title.is_empty() {
            return Err(ProviderError::InvalidInput(
                "bandcamp purchased track title must not be empty".to_string(),
            ));
        }

        let mut guard = self.state.write();
        guard.next_seq = guard.next_seq.saturating_add(1);
        let opaque_id = format!("purchase-{:06}", guard.next_seq);

        let track = Track {
            id: TrackRef::new(
                ProviderId::Bandcamp,
                AccountId::local_default(),
                opaque_id.clone(),
            ),
            title,
            artist: non_empty_or(artist.into(), "Unknown Artist"),
            album: non_empty_or(album.into(), "Bandcamp Purchase"),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms,
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: Some(codec),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url,
            attribution: Some("Bandcamp (User Purchased Download)".to_string()),
            replay_gain_db: None,
        };

        guard.entries.insert(
            opaque_id,
            BandcampEntry::PurchasedFile {
                track: track.clone(),
                file_path: validated_path,
            },
        );
        guard.status = AccountStatus::Connected {
            display_name: BANDCAMP_CONNECTED_LABEL.to_string(),
        };

        Ok(track)
    }

    /// Registers an external Bandcamp web release link (`https://*.bandcamp.com/...`).
    ///
    /// Playback resolution for this entry always returns [`PlaybackSource::ExternalOnly`]
    /// and never attempts to stream or scrape audio from Bandcamp.
    pub fn add_external_link(
        &self,
        url: &str,
        title: impl Into<String>,
        artist: impl Into<String>,
        album: impl Into<String>,
    ) -> Result<Track, ProviderError> {
        let validated_url: String = validate_bandcamp_url(url)?.into();
        let title = title.into().trim().to_string();
        if title.is_empty() {
            return Err(ProviderError::InvalidInput(
                "bandcamp external link title must not be empty".to_string(),
            ));
        }

        let mut guard = self.state.write();
        guard.next_seq = guard.next_seq.saturating_add(1);
        let opaque_id = format!("link-{:06}", guard.next_seq);

        let track = Track {
            id: TrackRef::new(
                ProviderId::Bandcamp,
                AccountId::local_default(),
                opaque_id.clone(),
            ),
            title,
            artist: non_empty_or(artist.into(), "Unknown Artist"),
            album: non_empty_or(album.into(), "Bandcamp Release"),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: 0,
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: None,
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(validated_url.clone()),
            attribution: Some("Bandcamp (External Web Link)".to_string()),
            replay_gain_db: None,
        };

        guard.entries.insert(
            opaque_id,
            BandcampEntry::ExternalLink {
                track: track.clone(),
                url: validated_url,
            },
        );
        guard.status = AccountStatus::Connected {
            display_name: BANDCAMP_CONNECTED_LABEL.to_string(),
        };

        Ok(track)
    }

    /// Returns the number of registered local purchases and external Bandcamp links.
    pub fn item_count(&self) -> usize {
        self.state.read().entries.len()
    }
}

#[async_trait]
impl MusicProvider for BandcampProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Bandcamp
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: true,
            library: true,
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

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate::default_for(ProviderId::Bandcamp)
    }

    fn account_status(&self) -> AccountStatus {
        self.state.read().status.clone()
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let needle = query.trim().to_ascii_lowercase();
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let offset = parse_offset_cursor(page.cursor.as_deref())? as usize;

        let matched: Vec<Track> = {
            let guard = self.state.read();
            guard
                .entries
                .values()
                .map(BandcampEntry::track)
                .filter(|track| {
                    if needle.is_empty() {
                        return true;
                    }
                    track.title.to_ascii_lowercase().contains(&needle)
                        || track.artist.to_ascii_lowercase().contains(&needle)
                        || track.album.to_ascii_lowercase().contains(&needle)
                        || track
                            .external_url
                            .as_deref()
                            .map(|u| u.to_ascii_lowercase().contains(&needle))
                            .unwrap_or(false)
                })
                .cloned()
                .collect()
        };

        let page_tracks = paginate_vec(matched, offset, limit);
        Ok(SearchResult {
            tracks: page_tracks,
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
        })
    }

    async fn library_tracks(&self, page: PageRequest) -> Result<Page<Track>, ProviderError> {
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let offset = parse_offset_cursor(page.cursor.as_deref())? as usize;

        let all_tracks: Vec<Track> = {
            let guard = self.state.read();
            guard
                .entries
                .values()
                .map(|entry| entry.track().clone())
                .collect()
        };

        Ok(paginate_vec(all_tracks, offset, limit))
    }

    async fn playlists(&self, _page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        Err(ProviderError::Unsupported(
            "Bandcamp does not offer a public playlists API".to_string(),
        ))
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Bandcamp {
            return Err(ProviderError::InvalidInput(format!(
                "track belongs to provider {}, expected bandcamp",
                track.provider
            )));
        }

        let maybe_entry = self.state.read().entries.get(&track.opaque_id).cloned();
        if let Some(entry) = maybe_entry {
            return match entry {
                BandcampEntry::PurchasedFile { file_path, .. } => {
                    Ok(PlaybackSource::NativeFile { path: file_path })
                }
                BandcampEntry::ExternalLink { url, .. } => Ok(PlaybackSource::ExternalOnly {
                    url,
                    reason: BANDCAMP_EXTERNAL_ONLY_REASON.to_string(),
                }),
            };
        }

        // Direct Bandcamp HTTPS URLs passed as `opaque_id` resolve strictly to `ExternalOnly`.
        let validated = validate_bandcamp_url(&track.opaque_id)?;
        Ok(PlaybackSource::ExternalOnly {
            url: validated.into(),
            reason: BANDCAMP_EXTERNAL_ONLY_REASON.to_string(),
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        let mut guard = self.state.write();
        guard.entries.clear();
        guard.status = AccountStatus::Disconnected;
        tracing::info!("disconnected Bandcamp provider and cleared registered items");
        Ok(())
    }
}

fn non_empty_or(value: String, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<u32, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) if raw.trim().is_empty() => Ok(0),
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            ProviderError::InvalidInput(
                "bandcamp pagination cursor must be an integer offset".into(),
            )
        }),
    }
}

fn paginate_vec<T>(items: Vec<T>, offset: usize, limit: usize) -> Page<T> {
    let total = items.len() as u64;
    let slice: Vec<T> = items.into_iter().skip(offset).take(limit).collect();
    let next_offset = offset.saturating_add(slice.len());
    let next_cursor = if (next_offset as u64) < total && !slice.is_empty() {
        Some(next_offset.to_string())
    } else {
        None
    };

    Page {
        items: slice,
        next_cursor,
        total: Some(total),
    }
}

#[cfg(test)]
mod tests {
    use nmp_core::PolicyStatus;

    use super::*;

    #[tokio::test]
    async fn new_default_policy_and_capabilities_are_honest() {
        let provider = BandcampProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Bandcamp);
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert_eq!(provider.item_count(), 0);

        let gate = provider.policy_gate();
        assert_eq!(gate.status, PolicyStatus::ExternalOnly);
        assert!(!gate.allows_dsp_pipeline);
        assert!(!gate.allows_audio_cache);
        assert!(gate.requires_attribution);

        let caps = provider.capabilities();
        assert_eq!(caps.playback_backend, PlaybackBackend::ExternalLink);
        assert!(!caps.playlists);
        assert!(!caps.dsp_allowed);

        assert!(matches!(
            provider.playlists(PageRequest::default()).await,
            Err(ProviderError::Unsupported(_))
        ));
    }

    #[test]
    fn validates_bandcamp_https_urls_strictly() {
        let valid = [
            "https://artist.bandcamp.com/track/alpine-drift",
            "https://sub.artist-name.bandcamp.com/album/winter-tapes",
            "https://bandcamp.com/discover",
        ];
        for url in valid {
            assert!(
                validate_bandcamp_url(url).is_ok(),
                "expected valid Bandcamp URL: {url}"
            );
        }

        let invalid = [
            "http://artist.bandcamp.com/track/insecure",
            "https://evilbandcamp.com/track/spoof",
            "https://bandcamp.com.evil.org/track/spoof",
            "https://.bandcamp.com/track/empty-label",
            "https://-artist.bandcamp.com/track/leading-hyphen",
            "https://user:pass@artist.bandcamp.com/track/creds",
            "https://127.0.0.1/track/loopback",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "",
        ];
        for url in invalid {
            assert!(
                matches!(
                    validate_bandcamp_url(url),
                    Err(ProviderError::InvalidInput(_))
                ),
                "expected invalid Bandcamp URL to be rejected: {url}"
            );
        }
    }

    #[tokio::test]
    async fn external_link_enforces_external_only_boundary_never_stream() {
        let provider = BandcampProvider::new_default();
        let track = provider
            .add_external_link(
                "https://nordicensemble.bandcamp.com/track/quiet-fjord",
                "Quiet Fjord",
                "Nordic Ensemble",
                "Coastal Studies",
            )
            .expect("valid external Bandcamp link");

        assert!(matches!(
            provider.account_status(),
            AccountStatus::Connected { .. }
        ));

        let playback = provider
            .resolve_playback(&track.id)
            .await
            .expect("resolve external link");
        match playback {
            PlaybackSource::ExternalOnly { url, reason } => {
                assert_eq!(url, "https://nordicensemble.bandcamp.com/track/quiet-fjord");
                assert!(reason.contains("Bandcamp"));
            }
            other => panic!("Bandcamp external link MUST resolve to ExternalOnly, got {other:?}"),
        }

        // Direct Bandcamp URL in opaque_id also resolves strictly to ExternalOnly.
        let direct_ref = TrackRef::new(
            ProviderId::Bandcamp,
            AccountId::local_default(),
            "https://synthstudio.bandcamp.com/album/night-echoes",
        );
        let direct_playback = provider
            .resolve_playback(&direct_ref)
            .await
            .expect("resolve direct external URL");
        assert!(matches!(
            direct_playback,
            PlaybackSource::ExternalOnly { .. }
        ));

        // Non-Bandcamp URL in opaque_id is strictly rejected.
        let spoof_ref = TrackRef::new(
            ProviderId::Bandcamp,
            AccountId::local_default(),
            "https://evil.example.com/track/fake",
        );
        assert!(matches!(
            provider.resolve_playback(&spoof_ref).await,
            Err(ProviderError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn purchased_local_file_resolves_to_native_file_and_disconnect_clears_state() {
        let tmp = tempfile::tempdir().expect("create temp dir");
        let audio_file = tmp.path().join("01-mountain-prelude.flac");
        std::fs::write(&audio_file, b"fLaC-mock-user-purchase").expect("write dummy file");

        let provider = BandcampProvider::new_default();
        let track = provider
            .add_purchased_file(
                &audio_file,
                "Mountain Prelude",
                "Cedar Quartet",
                "Highland Sketches",
                210_000,
                Some("https://cedarquartet.bandcamp.com/album/highland-sketches"),
            )
            .expect("register local Bandcamp purchase");

        assert_eq!(track.codec.as_deref(), Some("FLAC"));
        assert_eq!(provider.item_count(), 1);

        let search_res = provider
            .search("mountain", PageRequest::default())
            .await
            .expect("search should succeed");
        assert_eq!(search_res.tracks.len(), 1);
        assert_eq!(search_res.tracks.items[0].id, track.id);

        let library = provider
            .library_tracks(PageRequest::default())
            .await
            .expect("library should succeed");
        assert_eq!(library.items.len(), 1);

        let playback = provider
            .resolve_playback(&track.id)
            .await
            .expect("resolve local purchase");
        match playback {
            PlaybackSource::NativeFile { path } => {
                assert_eq!(path, audio_file.to_str().unwrap());
            }
            other => panic!("expected NativeFile for purchased download, got {other:?}"),
        }

        // Reject path traversal and non-audio files.
        assert!(matches!(
            provider.add_purchased_file("../escape.flac", "Bad", "A", "B", 1000, None),
            Err(ProviderError::InvalidInput(_))
        ));
        assert!(matches!(
            provider.add_purchased_file(tmp.path().join("script.sh"), "Bad", "A", "B", 1000, None),
            Err(ProviderError::InvalidInput(_))
        ));

        provider.disconnect().await.expect("disconnect");
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert_eq!(provider.item_count(), 0);
        assert!(provider
            .library_tracks(PageRequest::default())
            .await
            .expect("empty library after disconnect")
            .is_empty());
    }
}
