//! Native Internet Radio (HTTP/HTTPS Icecast, Shoutcast, M3U/PLS) provider (`ProviderId::Radio`).
//!
//! Pre-populated with clean, user-editable HTTPS descriptors for public-interest and
//! listener-supported radio streams. Every stream URL — whether curated, added manually,
//! imported from M3U/M3U8/PLS, or resolved for playback — is strictly validated with
//! [`nmp_core::validate_remote_audio_url`] to block SSRF, non-HTTP(S) schemes (`file://`,
//! `ftp://`), loopback/private/metadata IP addresses, and embedded credentials.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use nmp_core::{
    parse_m3u, parse_pls, validate_remote_audio_url, AccountId, AccountStatus, Album, Artist,
    ArtworkRef, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PlaylistEntry,
    PolicyGate, ProviderId, Track, TrackRef,
};
use parking_lot::RwLock;

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Maximum page size accepted by [`RadioProvider`] paginated endpoints.
const MAX_PAGE_LIMIT: u32 = 500;

/// Static descriptor for a curated public-interest / listener-supported HTTPS stream.
struct CuratedStation {
    opaque_id: &'static str,
    title: &'static str,
    broadcaster: &'static str,
    genre: &'static str,
    stream_url: &'static str,
    bitrate_kbps: u32,
    attribution: &'static str,
    swiss_public: bool,
}

/// Curated public-interest and listener-supported HTTPS radio stream descriptors.
///
/// All URLs use strictly HTTPS and are clearly marked as user-editable HTTPS streams.
const CURATED_STATIONS: &[CuratedStation] = &[
    CuratedStation {
        opaque_id: "radio:srg-srf3",
        title: "SRF 3 (User-Editable HTTPS Stream)",
        broadcaster: "SRG SSR Swiss Public Radio",
        genre: "Public Radio / Pop & Rock",
        stream_url: "https://stream.srg-ssr.ch/m/drs3/mp3_128",
        bitrate_kbps: 128,
        attribution: "SRG SSR Swiss Public Radio — user-editable HTTPS stream",
        swiss_public: true,
    },
    CuratedStation {
        opaque_id: "radio:srg-swiss-classic",
        title: "Radio Swiss Classic (User-Editable HTTPS Stream)",
        broadcaster: "SRG SSR Swiss Public Radio",
        genre: "Classical",
        stream_url: "https://stream.srg-ssr.ch/m/rsc_de/mp3_128",
        bitrate_kbps: 128,
        attribution: "SRG SSR Radio Swiss Classic — user-editable HTTPS stream",
        swiss_public: true,
    },
    CuratedStation {
        opaque_id: "radio:srg-swiss-jazz",
        title: "Radio Swiss Jazz (User-Editable HTTPS Stream)",
        broadcaster: "SRG SSR Swiss Public Radio",
        genre: "Jazz",
        stream_url: "https://stream.srg-ssr.ch/m/rsj/mp3_128",
        bitrate_kbps: 128,
        attribution: "SRG SSR Radio Swiss Jazz — user-editable HTTPS stream",
        swiss_public: true,
    },
    CuratedStation {
        opaque_id: "radio:somafm-groove-salad",
        title: "SomaFM Groove Salad (User-Editable HTTPS Stream)",
        broadcaster: "SomaFM Listener-Supported",
        genre: "Ambient / Downtempo",
        stream_url: "https://ice1.somafm.com/groovesalad-128-mp3",
        bitrate_kbps: 128,
        attribution: "SomaFM Listener-Supported Radio — user-editable HTTPS stream",
        swiss_public: false,
    },
    CuratedStation {
        opaque_id: "radio:somafm-drone-zone",
        title: "SomaFM Drone Zone (User-Editable HTTPS Stream)",
        broadcaster: "SomaFM Listener-Supported",
        genre: "Ambient / Atmospheric",
        stream_url: "https://ice1.somafm.com/dronezone-128-mp3",
        bitrate_kbps: 128,
        attribution: "SomaFM Listener-Supported Radio — user-editable HTTPS stream",
        swiss_public: false,
    },
    CuratedStation {
        opaque_id: "radio:radio-paradise-main",
        title: "Radio Paradise Main Mix (User-Editable HTTPS Stream)",
        broadcaster: "Radio Paradise Listener-Supported",
        genre: "Eclectic / Alternative",
        stream_url: "https://stream.radioparadise.com/mp3-192",
        bitrate_kbps: 192,
        attribution: "Radio Paradise Listener-Supported — user-editable HTTPS stream",
        swiss_public: false,
    },
    CuratedStation {
        opaque_id: "radio:fip-france",
        title: "FIP Radio France (User-Editable HTTPS Stream)",
        broadcaster: "Radio France Public Broadcaster",
        genre: "Eclectic / Public Radio",
        stream_url: "https://icecast.radiofrance.fr/fip-midfi.mp3",
        bitrate_kbps: 128,
        attribution: "Radio France Public Broadcaster — user-editable HTTPS stream",
        swiss_public: false,
    },
];

#[derive(Default)]
struct RadioLibraryState {
    stations: Vec<Track>,
    /// Pre-lowercased haystacks aligned 1:1 with `stations`.
    search_haystacks: Vec<String>,
    /// Maps `track.id.opaque_id` -> index into `stations`.
    station_index: HashMap<String, usize>,
    /// Maps `track.id.opaque_id` -> validated stream URL.
    stream_urls: HashMap<String, String>,
    /// Curated and imported radio station playlists.
    playlists: Vec<Playlist>,
    /// Maps `playlist.id.opaque_id` -> index into `playlists`.
    playlist_index: HashMap<String, usize>,
}

impl RadioLibraryState {
    fn upsert_station(&mut self, track: Track, validated_url: String) {
        let opaque_id = track.id.opaque_id.clone();
        let haystack = build_station_haystack(&track, &validated_url);

        if let Some(&idx) = self.station_index.get(&opaque_id) {
            self.stations[idx] = track;
            self.search_haystacks[idx] = haystack;
            self.stream_urls.insert(opaque_id, validated_url);
        } else {
            let idx = self.stations.len();
            self.stations.push(track);
            self.search_haystacks.push(haystack);
            self.station_index.insert(opaque_id.clone(), idx);
            self.stream_urls.insert(opaque_id, validated_url);
        }
    }

    fn upsert_playlist(&mut self, playlist: Playlist) {
        let opaque_id = playlist.id.opaque_id.clone();
        if let Some(&idx) = self.playlist_index.get(&opaque_id) {
            self.playlists[idx] = playlist;
        } else {
            let idx = self.playlists.len();
            self.playlists.push(playlist);
            self.playlist_index.insert(opaque_id, idx);
        }
    }
}

/// Native Internet Radio provider (`ProviderId::Radio`).
pub struct RadioProvider {
    state: RwLock<RadioLibraryState>,
}

impl std::fmt::Debug for RadioProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.read();
        f.debug_struct("RadioProvider")
            .field("station_count", &state.stations.len())
            .field("playlist_count", &state.playlists.len())
            .finish()
    }
}

impl Default for RadioProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

impl RadioProvider {
    /// Creates a [`RadioProvider`] pre-populated with curated public-interest and
    /// listener-supported HTTPS radio stream descriptors.
    pub fn new_default() -> Self {
        let mut state = RadioLibraryState::default();
        let mut all_curated = Vec::with_capacity(CURATED_STATIONS.len());
        let mut swiss_curated = Vec::new();

        for spec in CURATED_STATIONS {
            let validated = validate_remote_audio_url(spec.stream_url)
                .expect("curated HTTPS radio station URL must pass SSRF validation");
            let url_str = validated.to_string();

            let track = Track {
                id: TrackRef::new(
                    ProviderId::Radio,
                    AccountId::local_default(),
                    spec.opaque_id,
                ),
                title: spec.title.to_string(),
                artist: spec.broadcaster.to_string(),
                album: "Internet Radio (Live HTTPS Stream)".to_string(),
                album_artist: None,
                track_number: None,
                disc_number: None,
                duration_ms: 0,
                year: None,
                genre: Some(spec.genre.to_string()),
                artwork: ArtworkRef::None,
                codec: Some("MP3".to_string()),
                sample_rate_hz: Some(44_100),
                bitrate_kbps: Some(spec.bitrate_kbps),
                external_url: Some(url_str.clone()),
                attribution: Some(spec.attribution.to_string()),
                replay_gain_db: None,
            };

            state.upsert_station(track.clone(), url_str);
            if spec.swiss_public {
                swiss_curated.push(track.clone());
            }
            all_curated.push(track);
        }

        state.upsert_playlist(Playlist {
            id: TrackRef::new(
                ProviderId::Radio,
                AccountId::local_default(),
                "radio:playlist:curated",
            ),
            name: "Curated Public & Listener-Supported Radio".to_string(),
            description: Some(
                "User-editable HTTPS streams for public-interest and listener-supported radio."
                    .to_string(),
            ),
            owner: Some("Internet Radio (HTTP/S)".to_string()),
            track_count: all_curated.len() as u32,
            tracks: all_curated,
            editable: true,
        });

        state.upsert_playlist(Playlist {
            id: TrackRef::new(
                ProviderId::Radio,
                AccountId::local_default(),
                "radio:playlist:swiss-public",
            ),
            name: "Swiss Public Radio (SRG SSR)".to_string(),
            description: Some("User-editable HTTPS streams for SRG SSR public radio.".to_string()),
            owner: Some("SRG SSR".to_string()),
            track_count: swiss_curated.len() as u32,
            tracks: swiss_curated,
            editable: true,
        });

        Self {
            state: RwLock::new(state),
        }
    }

    /// Creates an empty [`RadioProvider`] without curated default stations.
    pub fn empty() -> Self {
        Self {
            state: RwLock::new(RadioLibraryState::default()),
        }
    }

    /// Returns the number of registered radio stations.
    pub fn station_count(&self) -> usize {
        self.state.read().stations.len()
    }

    /// Adds or updates a single Internet Radio station after validating its stream URL
    /// with [`nmp_core::validate_remote_audio_url`].
    pub fn add_station(
        &self,
        name: impl Into<String>,
        stream_url: impl AsRef<str>,
        genre: Option<String>,
        attribution: Option<String>,
    ) -> Result<Track, ProviderError> {
        let validated = validate_remote_audio_url(stream_url.as_ref())
            .map_err(|err| ProviderError::InvalidInput(err.to_string()))?;
        let url_str = validated.to_string();

        let raw_name = name.into();
        let title = if raw_name.trim().is_empty() {
            derive_station_title_from_url(&validated)
        } else {
            raw_name.trim().to_string()
        };

        let host_label = validated.host_str().unwrap_or("Internet Radio").to_string();

        let track = Track {
            id: TrackRef::new(
                ProviderId::Radio,
                AccountId::local_default(),
                format!("radio:url:{url_str}"),
            ),
            title,
            artist: host_label.clone(),
            album: "User-Added Internet Radio".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: 0,
            year: None,
            genre: genre.or_else(|| Some("Internet Radio".to_string())),
            artwork: ArtworkRef::None,
            codec: Some(infer_codec_from_url(&url_str)),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(url_str.clone()),
            attribution: Some(
                attribution.unwrap_or_else(|| format!("User-configured stream ({host_label})")),
            ),
            replay_gain_db: None,
        };

        self.state.write().upsert_station(track.clone(), url_str);
        Ok(track)
    }

    /// Imports Internet Radio streams from M3U / Extended M3U8 text.
    ///
    /// Every entry URL is validated with [`nmp_core::validate_remote_audio_url`] before
    /// any station is added; if any entry is invalid or fails SSRF checks, the entire import
    /// returns [`ProviderError::InvalidInput`] without mutating state.
    pub fn import_m3u(&self, content: &str) -> Result<usize, ProviderError> {
        let entries =
            parse_m3u(content).map_err(|err| ProviderError::InvalidInput(err.to_string()))?;
        self.import_validated_entries(
            &entries,
            "radio:playlist:imported-m3u",
            "Imported M3U Radio Stations",
        )
    }

    /// Imports Internet Radio streams from PLS (`[playlist]`) text.
    ///
    /// Every entry URL is validated with [`nmp_core::validate_remote_audio_url`] before
    /// any station is added; if any entry is invalid or fails SSRF checks, the entire import
    /// returns [`ProviderError::InvalidInput`] without mutating state.
    pub fn import_pls(&self, content: &str) -> Result<usize, ProviderError> {
        let entries =
            parse_pls(content).map_err(|err| ProviderError::InvalidInput(err.to_string()))?;
        self.import_validated_entries(
            &entries,
            "radio:playlist:imported-pls",
            "Imported PLS Radio Stations",
        )
    }

    fn import_validated_entries(
        &self,
        entries: &[PlaylistEntry],
        playlist_id: &str,
        playlist_name: &str,
    ) -> Result<usize, ProviderError> {
        // Validate every URL atomically before mutating state.
        let mut prepared: Vec<(Track, String)> = Vec::with_capacity(entries.len());
        for entry in entries {
            let validated = validate_remote_audio_url(&entry.location)
                .map_err(|err| ProviderError::InvalidInput(err.to_string()))?;
            let url_str = validated.to_string();

            let title = entry
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| derive_station_title_from_url(&validated));

            let host_label = validated.host_str().unwrap_or("Internet Radio").to_string();

            let duration_ms = entry
                .duration_secs
                .map(|secs| secs.saturating_mul(1_000))
                .unwrap_or(0);

            let track = Track {
                id: TrackRef::new(
                    ProviderId::Radio,
                    AccountId::local_default(),
                    format!("radio:url:{url_str}"),
                ),
                title,
                artist: host_label.clone(),
                album: playlist_name.to_string(),
                album_artist: None,
                track_number: None,
                disc_number: None,
                duration_ms,
                year: None,
                genre: Some("Internet Radio".to_string()),
                artwork: ArtworkRef::None,
                codec: Some(infer_codec_from_url(&url_str)),
                sample_rate_hz: None,
                bitrate_kbps: None,
                external_url: Some(url_str.clone()),
                attribution: Some(format!("Imported radio stream ({host_label})")),
                replay_gain_db: None,
            };

            prepared.push((track, url_str));
        }

        let imported_count = prepared.len();
        if imported_count == 0 {
            return Ok(0);
        }

        let mut playlist_tracks = Vec::with_capacity(imported_count);
        let mut state = self.state.write();
        for (track, url_str) in prepared {
            playlist_tracks.push(track.clone());
            state.upsert_station(track, url_str);
        }

        state.upsert_playlist(Playlist {
            id: TrackRef::new(ProviderId::Radio, AccountId::local_default(), playlist_id),
            name: playlist_name.to_string(),
            description: Some(format!(
                "{imported_count} validated HTTP/HTTPS radio stream(s)."
            )),
            owner: Some("Internet Radio (HTTP/S)".to_string()),
            track_count: playlist_tracks.len() as u32,
            tracks: playlist_tracks,
            editable: true,
        });

        Ok(imported_count)
    }
}

#[async_trait]
impl MusicProvider for RadioProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Radio
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: true,
            library: true,
            playlists: true,
            likes: true,
            playlist_mutations: true,
            seek: false,
            background_playback: true,
            quality_selection: false,
            offline_cache: false,
            dsp_allowed: true,
            playback_backend: PlaybackBackend::NativeAuthorized,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate::default_for(ProviderId::Radio)
    }

    fn account_status(&self) -> AccountStatus {
        AccountStatus::Connected {
            display_name: "Internet Radio (HTTP/S)".into(),
        }
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let offset = parse_offset_cursor(&page.cursor)?;
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchResult::empty());
        }

        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let needle = trimmed.to_lowercase();
        let terms: Vec<&str> = needle.split_whitespace().collect();

        let state = self.state.read();
        let mut matched_tracks = Vec::with_capacity(limit.min(state.stations.len()));
        let mut total_matches: usize = 0;

        let mut albums: Vec<Album> = Vec::new();
        let mut seen_albums: HashMap<(&str, &str), usize> = HashMap::new();
        let mut artists: Vec<Artist> = Vec::new();
        let mut seen_artists: HashSet<&str> = HashSet::new();

        for (idx, haystack) in state.search_haystacks.iter().enumerate() {
            if !terms.iter().all(|term| haystack.contains(term)) {
                continue;
            }

            let station = &state.stations[idx];
            if total_matches >= offset && matched_tracks.len() < limit {
                matched_tracks.push(station.clone());
            }

            let album_key = (station.artist.as_str(), station.album.as_str());
            if let Some(&album_idx) = seen_albums.get(&album_key) {
                albums[album_idx].track_count = albums[album_idx].track_count.saturating_add(1);
            } else {
                let album_idx = albums.len();
                seen_albums.insert(album_key, album_idx);
                albums.push(Album {
                    id: TrackRef::new(
                        ProviderId::Radio,
                        AccountId::local_default(),
                        format!("radio:group:{}:{}", station.artist, station.album),
                    ),
                    title: station.album.clone(),
                    artist: station.artist.clone(),
                    year: None,
                    track_count: 1,
                    artwork: station.artwork.clone(),
                });
            }

            if seen_artists.insert(station.artist.as_str()) {
                artists.push(Artist {
                    id: TrackRef::new(
                        ProviderId::Radio,
                        AccountId::local_default(),
                        format!("radio:broadcaster:{}", station.artist),
                    ),
                    name: station.artist.clone(),
                    album_count: None,
                });
            }

            total_matches += 1;
        }

        let playlists: Vec<Playlist> = state
            .playlists
            .iter()
            .filter(|pl| {
                let name_lower = pl.name.to_lowercase();
                let desc_lower = pl
                    .description
                    .as_deref()
                    .map(str::to_lowercase)
                    .unwrap_or_default();
                terms
                    .iter()
                    .all(|term| name_lower.contains(term) || desc_lower.contains(term))
            })
            .cloned()
            .collect();

        let next_cursor = if offset.saturating_add(matched_tracks.len()) < total_matches {
            Some((offset + matched_tracks.len()).to_string())
        } else {
            None
        };

        Ok(SearchResult {
            tracks: Page {
                items: matched_tracks,
                next_cursor,
                total: Some(total_matches as u64),
            },
            albums,
            artists,
            playlists,
        })
    }

    async fn library_tracks(&self, page: PageRequest) -> Result<Page<Track>, ProviderError> {
        let offset = parse_offset_cursor(&page.cursor)?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let state = self.state.read();
        Ok(paginate_slice(&state.stations, offset, limit))
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let offset = parse_offset_cursor(&page.cursor)?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let state = self.state.read();
        Ok(paginate_slice(&state.playlists, offset, limit))
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Radio {
            return Err(ProviderError::InvalidInput(format!(
                "RadioProvider cannot resolve track for provider {:?}",
                track.provider
            )));
        }

        let raw_url = {
            let state = self.state.read();
            state
                .stream_urls
                .get(&track.opaque_id)
                .cloned()
                .ok_or_else(|| {
                    ProviderError::InvalidInput(format!(
                        "radio station not found: {}",
                        track.opaque_id
                    ))
                })?
        };

        // Re-validate stream URL at playback resolution time as defense-in-depth against SSRF.
        let validated = validate_remote_audio_url(&raw_url)
            .map_err(|err| ProviderError::InvalidInput(err.to_string()))?;

        Ok(PlaybackSource::AuthorizedHttpStream {
            url: validated.to_string(),
            content_type: Some("audio/mpeg".into()),
            is_live: true,
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

fn build_station_haystack(track: &Track, stream_url: &str) -> String {
    let genre = track.genre.as_deref().unwrap_or("");
    let attribution = track.attribution.as_deref().unwrap_or("");
    format!(
        "{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}",
        track.title.to_lowercase(),
        track.artist.to_lowercase(),
        track.album.to_lowercase(),
        genre.to_lowercase(),
        attribution.to_lowercase(),
        stream_url.to_lowercase(),
    )
}

fn derive_station_title_from_url(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or("Internet Radio");
    let last_seg = url
        .path_segments()
        .and_then(|mut segs| segs.rfind(|s| !s.is_empty()));
    match last_seg {
        Some(seg) => format!("{host} ({seg})"),
        None => host.to_string(),
    }
}

fn infer_codec_from_url(url: &str) -> String {
    let lower = url.to_ascii_lowercase();
    if lower.contains("aac") || lower.ends_with(".m4a") {
        "AAC".to_string()
    } else if lower.contains("opus") {
        "Opus".to_string()
    } else if lower.contains("ogg") || lower.contains("vorbis") {
        "Ogg".to_string()
    } else if lower.contains("flac") {
        "FLAC".to_string()
    } else {
        "MP3".to_string()
    }
}

fn parse_offset_cursor(cursor: &Option<String>) -> Result<usize, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(0);
            }
            trimmed.parse::<usize>().map_err(|_| {
                ProviderError::InvalidInput(format!("invalid numeric pagination cursor: '{raw}'"))
            })
        }
    }
}

fn paginate_slice<T: Clone>(items: &[T], offset: usize, limit: usize) -> Page<T> {
    let total = items.len();
    if offset >= total {
        return Page {
            items: Vec::new(),
            next_cursor: None,
            total: Some(total as u64),
        };
    }

    let end = offset.saturating_add(limit).min(total);
    let page_items = items[offset..end].to_vec();
    let next_cursor = if end < total {
        Some(end.to_string())
    } else {
        None
    };

    Page {
        items: page_items,
        next_cursor,
        total: Some(total as u64),
    }
}

#[cfg(test)]
mod tests {
    use nmp_core::{
        AccountId, AccountStatus, PlaybackBackend, PlaybackSource, PolicyGate, ProviderId, TrackRef,
    };

    use super::*;

    #[tokio::test]
    async fn default_curated_stations_capabilities_policy_and_playback_resolution() {
        let provider = RadioProvider::new_default();

        assert_eq!(provider.id(), ProviderId::Radio);
        assert_eq!(
            provider.capabilities(),
            CapabilitySet {
                search: true,
                library: true,
                playlists: true,
                likes: true,
                playlist_mutations: true,
                seek: false,
                background_playback: true,
                quality_selection: false,
                offline_cache: false,
                dsp_allowed: true,
                playback_backend: PlaybackBackend::NativeAuthorized,
            }
        );
        assert_eq!(
            provider.policy_gate(),
            PolicyGate::default_for(ProviderId::Radio)
        );
        assert_eq!(
            provider.account_status(),
            AccountStatus::Connected {
                display_name: "Internet Radio (HTTP/S)".into(),
            }
        );

        let stations = provider
            .library_tracks(PageRequest::new(50))
            .await
            .expect("list curated stations");
        assert!(
            stations.len() >= 5,
            "should pre-populate curated HTTPS stations"
        );

        for station in &stations.items {
            assert_eq!(station.id.provider, ProviderId::Radio);
            assert!(
                station.attribution.is_some(),
                "radio stations must include attribution"
            );
            let url = station
                .external_url
                .as_deref()
                .expect("station must have external_url");
            assert!(
                url.starts_with("https://"),
                "all curated default stations must use HTTPS: {url}"
            );
            assert!(validate_remote_audio_url(url).is_ok());

            let resolved = provider
                .resolve_playback(&station.id)
                .await
                .expect("curated station must resolve for playback");
            assert_eq!(
                resolved,
                PlaybackSource::AuthorizedHttpStream {
                    url: url.to_string(),
                    content_type: Some("audio/mpeg".into()),
                    is_live: true,
                }
            );
        }

        let playlists = provider
            .playlists(PageRequest::new(20))
            .await
            .expect("list curated playlists");
        assert!(!playlists.is_empty());
    }

    #[tokio::test]
    async fn import_m3u_and_pls_registers_searchable_live_streams() {
        let provider = RadioProvider::empty();

        let m3u_sample = "\
#EXTM3U
#EXTINF:-1,Swiss Jazz Live
https://stream.srg-ssr.ch/m/rsj/mp3_128
#EXTINF:-1,SomaFM Space Station
https://ice1.somafm.com/spacestation-128-mp3
";
        let m3u_count = provider
            .import_m3u(m3u_sample)
            .expect("valid M3U import should succeed");
        assert_eq!(m3u_count, 2);

        let pls_sample = "\
[playlist]
NumberOfEntries=2
File1=https://stream.radioparadise.com/mp3-192
Title1=Radio Paradise Eclectic
Length1=-1
File2=https://icecast.radiofrance.fr/fip-midfi.mp3
Title2=FIP Public Radio
Length2=-1
Version=2
";
        let pls_count = provider
            .import_pls(pls_sample)
            .expect("valid PLS import should succeed");
        assert_eq!(pls_count, 2);
        assert_eq!(provider.station_count(), 4);

        // Search imported stations case-insensitively.
        let search = provider
            .search("SWISS JAZZ", PageRequest::new(10))
            .await
            .expect("search imported M3U station");
        assert_eq!(search.tracks.len(), 1);
        assert_eq!(search.tracks.items[0].title, "Swiss Jazz Live");

        let playback = provider
            .resolve_playback(&search.tracks.items[0].id)
            .await
            .expect("resolve imported station");
        assert_eq!(
            playback,
            PlaybackSource::AuthorizedHttpStream {
                url: "https://stream.srg-ssr.ch/m/rsj/mp3_128".to_string(),
                content_type: Some("audio/mpeg".into()),
                is_live: true,
            }
        );

        let playlists = provider
            .playlists(PageRequest::new(10))
            .await
            .expect("list imported playlists");
        assert_eq!(playlists.len(), 2);
    }

    #[test]
    fn ssrf_and_unsafe_urls_are_rejected_in_m3u_pls_and_add_station() {
        let provider = RadioProvider::empty();

        let unsafe_urls = [
            "file:///etc/passwd",
            "ftp://example.org/stream.mp3",
            "gopher://example.org/1",
            "http://127.0.0.1:8000/live.mp3",
            "http://localhost/live.mp3",
            "http://sub.localhost/live.mp3",
            "http://radio.local/live.mp3",
            "http://metadata.internal/live.mp3",
            "http://10.0.0.1/live.mp3",
            "http://172.16.0.1/live.mp3",
            "http://192.168.1.50/live.mp3",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/live.mp3",
            "http://0.0.0.0/live.mp3",
            "http://[::1]/live.mp3",
            "http://[fc00::1]/live.mp3",
            "http://[fe80::1]/live.mp3",
            "http://[::ffff:127.0.0.1]/live.mp3",
            "https://user:secret@stream.example.org/live.mp3",
            "https://token@stream.example.org/live.mp3",
        ];

        for bad_url in unsafe_urls {
            // Direct station add must reject.
            assert!(
                matches!(
                    provider.add_station("Bad Station", bad_url, None, None),
                    Err(ProviderError::InvalidInput(_))
                ),
                "add_station must reject unsafe URL: {bad_url}"
            );

            // M3U mixing a valid URL + unsafe URL must reject atomically.
            let m3u = format!(
                "#EXTM3U\n#EXTINF:-1,Valid\nhttps://ice1.somafm.com/groovesalad-128-mp3\n#EXTINF:-1,Bad\n{bad_url}\n"
            );
            assert!(
                matches!(
                    provider.import_m3u(&m3u),
                    Err(ProviderError::InvalidInput(_))
                ),
                "import_m3u must reject unsafe URL: {bad_url}"
            );

            // PLS containing unsafe URL must reject atomically.
            let pls = format!(
                "[playlist]\nNumberOfEntries=2\nFile1=https://ice1.somafm.com/groovesalad-128-mp3\nTitle1=Valid\nFile2={bad_url}\nTitle2=Bad\n"
            );
            assert!(
                matches!(
                    provider.import_pls(&pls),
                    Err(ProviderError::InvalidInput(_))
                ),
                "import_pls must reject unsafe URL: {bad_url}"
            );
        }

        // Atomic validation means none of the valid entries from rejected playlists were persisted.
        assert_eq!(provider.station_count(), 0);
    }

    #[tokio::test]
    async fn resolve_playback_revalidates_url_and_handles_pagination() {
        let provider = RadioProvider::new_default();

        // Wrong provider id is rejected.
        let local_ref = TrackRef::local("/music/test.wav");
        assert!(matches!(
            provider.resolve_playback(&local_ref).await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Unknown station id is rejected.
        let unknown = TrackRef::new(
            ProviderId::Radio,
            AccountId::local_default(),
            "radio:missing",
        );
        assert!(matches!(
            provider.resolve_playback(&unknown).await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Defense-in-depth: even if an unsafe URL were forced into internal state,
        // resolve_playback re-validates via validate_remote_audio_url and rejects it.
        let poisoned_id = "radio:poisoned-ssrf";
        provider.state.write().stream_urls.insert(
            poisoned_id.to_string(),
            "http://127.0.0.1:8080/internal".to_string(),
        );
        let poisoned_ref =
            TrackRef::new(ProviderId::Radio, AccountId::local_default(), poisoned_id);
        assert!(matches!(
            provider.resolve_playback(&poisoned_ref).await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Numeric offset pagination across stations.
        let p1 = provider
            .library_tracks(PageRequest::new(3))
            .await
            .expect("page 1");
        assert_eq!(p1.len(), 3);
        assert_eq!(p1.next_cursor.as_deref(), Some("3"));

        let p2 = provider
            .library_tracks(PageRequest::with_cursor("3", 3))
            .await
            .expect("page 2");
        assert_eq!(p2.len(), 3);
        assert_ne!(p1.items[0].id, p2.items[0].id);

        // Non-numeric cursor is rejected.
        assert!(matches!(
            provider
                .library_tracks(PageRequest::with_cursor("abc", 3))
                .await,
            Err(ProviderError::InvalidInput(_))
        ));
    }
}
