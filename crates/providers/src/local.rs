//! Native local filesystem music library provider (`ProviderId::Local`).
//!
//! Recursively scans user-owned audio directories (`.flac`, `.mp3`, `.aac`, `.m4a`,
//! `.ogg`, `.opus`, `.wav`), extracts real metadata via header/tag-only
//! [`nmp_audio::probe_file_metadata`] (never decoding PCM audio packets into RAM) with
//! lightweight header/filename fallbacks, imports local `.m3u`/`.m3u8` playlists using
//! traversal-safe path validation, and maintains a pre-lowercased in-memory index for
//! sub-10ms case-insensitive search across 10,000+ tracks.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

use async_trait::async_trait;
use nmp_core::{
    parse_m3u, validate_local_playlist_path, AccountId, AccountStatus, Album, Artist, ArtworkRef,
    CapabilitySet, PlaybackBackend, PlaybackSource, Playlist, PolicyGate, ProviderId, Track,
    TrackRef,
};
use parking_lot::RwLock;
use walkdir::WalkDir;

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Maximum page size accepted by [`LocalProvider`] paginated endpoints.
const MAX_PAGE_LIMIT: u32 = 1_000;

/// Maximum unique albums or artists materialized per search call so broad queries stay sub-10ms.
const MAX_SEARCH_ENTITY_SUMMARY: usize = 100;

/// Supported audio file extensions (lowercase, without leading dot).
const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &["flac", "mp3", "aac", "m4a", "ogg", "opus", "wav"];

/// Supported local playlist file extensions (lowercase, without leading dot).
const SUPPORTED_PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8"];

/// Common cover artwork filenames checked inside each track's parent directory.
const COVER_ART_FILENAMES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "folder.jpg",
    "folder.png",
    "front.jpg",
    "front.png",
];

#[derive(Default)]
struct LocalLibraryState {
    tracks: Vec<Track>,
    /// Pre-lowercased `title\x1fartist\x1falbum` haystacks aligned 1:1 with `tracks`.
    search_haystacks: Vec<String>,
    /// Maps `track.id.opaque_id` -> index into `tracks`.
    track_index: HashMap<String, usize>,
    /// Maps `track.id.opaque_id` -> concrete filesystem path string for `resolve_playback`.
    file_paths: HashMap<String, String>,
    /// Imported or user-created local playlists.
    playlists: Vec<Playlist>,
    /// Maps `playlist.id.opaque_id` -> index into `playlists`.
    playlist_index: HashMap<String, usize>,
}

impl LocalLibraryState {
    fn with_capacity(cap: usize) -> Self {
        Self {
            tracks: Vec::with_capacity(cap),
            search_haystacks: Vec::with_capacity(cap),
            track_index: HashMap::with_capacity(cap),
            file_paths: HashMap::with_capacity(cap),
            playlists: Vec::new(),
            playlist_index: HashMap::new(),
        }
    }

    fn upsert_track(&mut self, track: Track, resolved_path: Option<String>) {
        let opaque_id = track.id.opaque_id.clone();
        let haystack = build_search_haystack(&track);
        let path_value = resolved_path.unwrap_or_else(|| opaque_id.clone());

        if let Some(&idx) = self.track_index.get(&opaque_id) {
            self.tracks[idx] = track;
            self.search_haystacks[idx] = haystack;
            self.file_paths.insert(opaque_id, path_value);
        } else {
            let idx = self.tracks.len();
            self.tracks.push(track);
            self.search_haystacks.push(haystack);
            self.track_index.insert(opaque_id.clone(), idx);
            self.file_paths.insert(opaque_id, path_value);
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

/// Native local filesystem music provider (`ProviderId::Local`).
pub struct LocalProvider {
    state: RwLock<LocalLibraryState>,
}

impl std::fmt::Debug for LocalProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.read();
        f.debug_struct("LocalProvider")
            .field("track_count", &state.tracks.len())
            .field("playlist_count", &state.playlists.len())
            .finish()
    }
}

impl Default for LocalProvider {
    fn default() -> Self {
        Self::new_default()
    }
}

impl LocalProvider {
    /// Creates an empty [`LocalProvider`] ready to scan local music directories.
    pub fn new_default() -> Self {
        Self {
            state: RwLock::new(LocalLibraryState::default()),
        }
    }

    /// Creates a [`LocalProvider`] pre-populated with the supplied [`Track`] collection.
    pub fn with_tracks(tracks: Vec<Track>) -> Self {
        let mut state = LocalLibraryState::with_capacity(tracks.len());
        for track in tracks {
            state.upsert_track(track, None);
        }
        Self {
            state: RwLock::new(state),
        }
    }

    /// Returns the number of indexed tracks currently in the local library.
    pub fn track_count(&self) -> usize {
        self.state.read().tracks.len()
    }

    /// Returns the number of playlists currently in the local library.
    pub fn playlist_count(&self) -> usize {
        self.state.read().playlists.len()
    }

    /// Inserts or updates a single [`Track`] in the in-memory local library index.
    pub fn add_track(&self, track: Track) {
        self.state.write().upsert_track(track, None);
    }

    /// Clears all indexed tracks and playlists from the in-memory library.
    pub fn clear(&self) {
        *self.state.write() = LocalLibraryState::default();
    }

    /// Recursively scans `root` for supported local audio files (`.flac`, `.mp3`, `.aac`,
    /// `.m4a`, `.ogg`, `.opus`, `.wav`) and `.m3u`/`.m3u8` playlists.
    ///
    /// Extracts real audio metadata via header/tag-only [`nmp_audio::probe_file_metadata`]
    /// without decoding PCM packets into RAM, falling back cleanly to
    /// lightweight header/filename probing when metadata tags or codec support are absent.
    /// Playlist entries are strictly validated via [`nmp_core::validate_local_playlist_path`]
    /// to prevent directory traversal or symlink escapes outside `root`.
    ///
    /// Returns the number of audio files scanned from `root`.
    pub fn scan_directory(&self, root: &Path) -> Result<usize, ProviderError> {
        if !root.exists() || !root.is_dir() {
            return Err(ProviderError::InvalidInput(format!(
                "local scan root does not exist or is not a directory: {}",
                root.display()
            )));
        }

        let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());

        let mut audio_files = Vec::new();
        let mut playlist_files = Vec::new();

        for entry_res in WalkDir::new(&canonical_root).follow_links(false) {
            let entry = match entry_res {
                Ok(entry) => entry,
                Err(err) => {
                    tracing::warn!(error = %err, "skipping unreadable directory entry during local scan");
                    continue;
                }
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let path = entry.path();
            if is_supported_audio_file(path) {
                audio_files.push(path.to_path_buf());
            } else if is_supported_playlist_file(path) {
                playlist_files.push(path.to_path_buf());
            }
        }

        audio_files.sort();
        playlist_files.sort();

        // Decode/probe outside the write lock so readers are never blocked by disk I/O.
        let mut probed_tracks: Vec<(Track, String)> = Vec::with_capacity(audio_files.len());
        for path in &audio_files {
            let track = probe_local_audio_file(&canonical_root, path);
            let path_str = path.to_string_lossy().into_owned();
            probed_tracks.push((track, path_str));
        }

        let scanned_count = probed_tracks.len();

        let mut state = self.state.write();
        for (track, path_str) in probed_tracks {
            state.upsert_track(track, Some(path_str));
        }

        for pl_path in &playlist_files {
            if let Err(err) = import_m3u_into_state(&mut state, &canonical_root, pl_path) {
                tracing::warn!(
                    playlist = %pl_path.display(),
                    error = %err,
                    "skipping invalid local M3U/M3U8 playlist during directory scan"
                );
            }
        }

        Ok(scanned_count)
    }

    /// Imports a single local `.m3u` or `.m3u8` playlist located within `allowed_root`.
    ///
    /// Every track path referenced in the playlist is validated with
    /// [`nmp_core::validate_local_playlist_path`] against `allowed_root`.
    pub fn import_m3u_file(
        &self,
        allowed_root: &Path,
        playlist_path: &Path,
    ) -> Result<Playlist, ProviderError> {
        let canonical_root =
            std::fs::canonicalize(allowed_root).unwrap_or_else(|_| allowed_root.to_path_buf());
        let safe_playlist = validate_local_playlist_path(&canonical_root, playlist_path)
            .map_err(|err| ProviderError::InvalidInput(err.to_string()))?;

        let mut state = self.state.write();
        import_m3u_into_state(&mut state, &canonical_root, &safe_playlist)
    }
}

#[async_trait]
impl MusicProvider for LocalProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: true,
            library: true,
            playlists: true,
            likes: true,
            playlist_mutations: true,
            seek: true,
            background_playback: true,
            quality_selection: false,
            offline_cache: true,
            dsp_allowed: true,
            playback_backend: PlaybackBackend::NativeAuthorized,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate::default_for(ProviderId::Local)
    }

    fn account_status(&self) -> AccountStatus {
        AccountStatus::Connected {
            display_name: "Local Library".into(),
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

        let mut matched_tracks = Vec::with_capacity(limit.min(state.tracks.len()));
        let mut total_matches: usize = 0;

        let mut albums: Vec<Album> = Vec::new();
        let mut seen_albums: HashMap<(&str, &str), usize> = HashMap::new();
        let mut artists: Vec<Artist> = Vec::new();
        let mut seen_artists: HashSet<&str> = HashSet::new();

        let single_term = if terms.len() == 1 {
            Some(terms[0])
        } else {
            None
        };

        for (idx, haystack) in state.search_haystacks.iter().enumerate() {
            let is_match = match single_term {
                Some(term) => haystack.contains(term),
                None => terms.iter().all(|term| haystack.contains(term)),
            };

            if !is_match {
                continue;
            }

            let track = &state.tracks[idx];
            if total_matches >= offset && matched_tracks.len() < limit {
                matched_tracks.push(track.clone());
            }

            // Collect bounded album summaries from matching tracks.
            let album_key = (track.artist.as_str(), track.album.as_str());
            if let Some(&album_idx) = seen_albums.get(&album_key) {
                albums[album_idx].track_count = albums[album_idx].track_count.saturating_add(1);
            } else if albums.len() < MAX_SEARCH_ENTITY_SUMMARY {
                let album_idx = albums.len();
                seen_albums.insert(album_key, album_idx);
                albums.push(Album {
                    id: TrackRef::local(format!("album:{}:{}", track.artist, track.album)),
                    title: track.album.clone(),
                    artist: track.artist.clone(),
                    year: track.year,
                    track_count: 1,
                    artwork: track.artwork.clone(),
                });
            }

            // Collect bounded artist summaries from matching tracks.
            if artists.len() < MAX_SEARCH_ENTITY_SUMMARY
                && seen_artists.insert(track.artist.as_str())
            {
                artists.push(Artist {
                    id: TrackRef::local(format!("artist:{}", track.artist)),
                    name: track.artist.clone(),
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
        Ok(paginate_slice(&state.tracks, offset, limit))
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let offset = parse_offset_cursor(&page.cursor)?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let state = self.state.read();
        Ok(paginate_slice(&state.playlists, offset, limit))
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Local {
            return Err(ProviderError::InvalidInput(format!(
                "LocalProvider cannot resolve track for provider {:?}",
                track.provider
            )));
        }

        let state = self.state.read();
        let Some(&idx) = state.track_index.get(&track.opaque_id) else {
            return Err(ProviderError::InvalidInput(format!(
                "local track not found in library: {}",
                track.opaque_id
            )));
        };

        let path = state
            .file_paths
            .get(&track.opaque_id)
            .cloned()
            .unwrap_or_else(|| state.tracks[idx].id.opaque_id.clone());

        Ok(PlaybackSource::NativeFile { path })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

fn build_search_haystack(track: &Track) -> String {
    let mut haystack =
        String::with_capacity(track.title.len() + track.artist.len() + track.album.len() + 2);
    haystack.push_str(&track.title.to_lowercase());
    haystack.push('\x1f');
    haystack.push_str(&track.artist.to_lowercase());
    haystack.push('\x1f');
    haystack.push_str(&track.album.to_lowercase());
    haystack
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

fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_AUDIO_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

fn is_supported_playlist_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_PLAYLIST_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

fn filename_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| "Untitled Track".to_string())
}

fn infer_artist_and_album(root: &Path, file_path: &Path) -> (String, String) {
    let rel = file_path.strip_prefix(root).unwrap_or(file_path);
    let parent_dirs: Vec<String> = rel
        .parent()
        .map(|p| {
            p.components()
                .filter_map(|c| c.as_os_str().to_str())
                .filter(|s| !s.is_empty() && *s != ".")
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    match parent_dirs.len() {
        0 => ("Unknown Artist".to_string(), "Local Library".to_string()),
        1 => ("Unknown Artist".to_string(), parent_dirs[0].clone()),
        n => (parent_dirs[n - 2].clone(), parent_dirs[n - 1].clone()),
    }
}

fn find_folder_artwork(file_path: &Path) -> ArtworkRef {
    let Some(dir) = file_path.parent() else {
        return ArtworkRef::None;
    };

    for candidate in COVER_ART_FILENAMES {
        let art_path = dir.join(candidate);
        if art_path.is_file() {
            return ArtworkRef::LocalPath(art_path.to_string_lossy().into_owned());
        }
    }

    ArtworkRef::None
}

fn fallback_codec_name(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_uppercase())
}

/// Lightweight RIFF/WAVE header probe used only if full decode fails.
fn probe_wav_header(path: &Path) -> Option<(u64, u32, u32)> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("wav") {
        return None;
    }

    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 44];
    file.read_exact(&mut header).ok()?;

    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" || &header[12..16] != b"fmt " {
        return None;
    }

    let sample_rate_hz = u32::from_le_bytes([header[24], header[25], header[26], header[27]]);
    let byte_rate = u32::from_le_bytes([header[28], header[29], header[30], header[31]]);
    let data_size = u32::from_le_bytes([header[40], header[41], header[42], header[43]]);

    if sample_rate_hz == 0 || byte_rate == 0 {
        return None;
    }

    let duration_ms = (u64::from(data_size).saturating_mul(1_000)) / u64::from(byte_rate);
    let bitrate_kbps = (u64::from(byte_rate).saturating_mul(8) / 1_000) as u32;
    Some((duration_ms, sample_rate_hz, bitrate_kbps))
}

fn estimate_bitrate_kbps(path: &Path, duration_ms: u64) -> Option<u32> {
    if duration_ms == 0 {
        return None;
    }
    let file_len = std::fs::metadata(path).ok()?.len();
    let kbps = file_len.saturating_mul(8) / duration_ms;
    u32::try_from(kbps).ok().filter(|&v| v > 0)
}

fn probe_local_audio_file(root: &Path, path: &Path) -> Track {
    let (inferred_artist, inferred_album) = infer_artist_and_album(root, path);
    let fallback_title = filename_stem(path);
    let artwork = find_folder_artwork(path);
    let path_str = path.to_string_lossy().into_owned();

    match nmp_audio::probe_file_metadata(path) {
        Ok(meta) => {
            let title = meta
                .title
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_title);
            let artist = meta
                .artist
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(inferred_artist);
            let album = meta
                .album
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(inferred_album);
            let bitrate_kbps = estimate_bitrate_kbps(path, meta.duration_ms);

            Track {
                id: TrackRef::new(ProviderId::Local, AccountId::local_default(), path_str),
                title,
                artist,
                album,
                album_artist: None,
                track_number: None,
                disc_number: None,
                duration_ms: meta.duration_ms,
                year: None,
                genre: None,
                artwork,
                codec: Some(meta.codec),
                sample_rate_hz: Some(meta.sample_rate_hz),
                bitrate_kbps,
                external_url: None,
                attribution: None,
                replay_gain_db: None,
            }
        }
        Err(err) => {
            tracing::debug!(
                path = %path.display(),
                error = %err,
                "falling back to lightweight header/filename metadata probe"
            );
            let (duration_ms, sample_rate_hz, bitrate_kbps) = match probe_wav_header(path) {
                Some((dur, sr, br)) => (dur, Some(sr), Some(br)),
                None => (0, None, None),
            };

            Track {
                id: TrackRef::new(ProviderId::Local, AccountId::local_default(), path_str),
                title: fallback_title,
                artist: inferred_artist,
                album: inferred_album,
                album_artist: None,
                track_number: None,
                disc_number: None,
                duration_ms,
                year: None,
                genre: None,
                artwork,
                codec: fallback_codec_name(path),
                sample_rate_hz,
                bitrate_kbps,
                external_url: None,
                attribution: None,
                replay_gain_db: None,
            }
        }
    }
}

fn import_m3u_into_state(
    state: &mut LocalLibraryState,
    allowed_root: &Path,
    playlist_path: &Path,
) -> Result<Playlist, ProviderError> {
    let content = std::fs::read_to_string(playlist_path).map_err(|err| {
        ProviderError::InvalidInput(format!(
            "failed to read local playlist '{}': {err}",
            playlist_path.display()
        ))
    })?;

    let entries =
        parse_m3u(&content).map_err(|err| ProviderError::InvalidInput(err.to_string()))?;

    let playlist_dir = playlist_path.parent().unwrap_or(allowed_root);
    let rel_playlist_dir = playlist_dir
        .strip_prefix(allowed_root)
        .unwrap_or_else(|_| Path::new(""));

    let mut playlist_tracks = Vec::new();
    for entry in entries {
        let loc_trimmed = entry.location.trim();
        if loc_trimmed.is_empty()
            || loc_trimmed.starts_with("http://")
            || loc_trimmed.starts_with("https://")
        {
            continue;
        }

        let raw_candidate = Path::new(loc_trimmed);
        let candidate_for_root = if raw_candidate.is_absolute() {
            raw_candidate.to_path_buf()
        } else {
            rel_playlist_dir.join(raw_candidate)
        };

        let safe_path = match validate_local_playlist_path(allowed_root, &candidate_for_root) {
            Ok(path) => path,
            Err(err) => {
                tracing::warn!(
                    playlist = %playlist_path.display(),
                    entry = %entry.location,
                    error = %err,
                    "rejecting unsafe local playlist path entry"
                );
                continue;
            }
        };

        let safe_path_str = safe_path.to_string_lossy().into_owned();
        if let Some(&idx) = state.track_index.get(&safe_path_str) {
            playlist_tracks.push(state.tracks[idx].clone());
        } else if safe_path.is_file() && is_supported_audio_file(&safe_path) {
            let mut track = probe_local_audio_file(allowed_root, &safe_path);
            if let Some(extinf_title) = entry.title.filter(|t| !t.trim().is_empty()) {
                track.title = extinf_title;
            }
            if track.duration_ms == 0 {
                if let Some(dur_secs) = entry.duration_secs {
                    track.duration_ms = dur_secs.saturating_mul(1_000);
                }
            }
            state.upsert_track(track.clone(), Some(safe_path_str));
            playlist_tracks.push(track);
        }
    }

    let playlist_name = filename_stem(playlist_path);
    let file_label = playlist_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("playlist.m3u8");
    let playlist = Playlist {
        id: TrackRef::local(format!("playlist:{}", playlist_path.to_string_lossy())),
        name: playlist_name,
        description: Some(format!("Imported local playlist ({file_label})")),
        owner: Some("Local Library".to_string()),
        track_count: playlist_tracks.len() as u32,
        tracks: playlist_tracks,
        editable: true,
    };

    state.upsert_playlist(playlist.clone());
    Ok(playlist)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nmp_core::{
        AccountId, AccountStatus, PlaybackBackend, PlaybackSource, PolicyGate, ProviderId, TrackRef,
    };
    use nmp_test_support::{generate_deterministic_tracks, write_fixture_library};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn capabilities_policy_and_account_status_match_contract() {
        let provider = LocalProvider::new_default();

        assert_eq!(provider.id(), ProviderId::Local);
        assert_eq!(
            provider.capabilities(),
            CapabilitySet {
                search: true,
                library: true,
                playlists: true,
                likes: true,
                playlist_mutations: true,
                seek: true,
                background_playback: true,
                quality_selection: false,
                offline_cache: true,
                dsp_allowed: true,
                playback_backend: PlaybackBackend::NativeAuthorized,
            }
        );
        assert_eq!(
            provider.policy_gate(),
            PolicyGate::default_for(ProviderId::Local)
        );
        assert_eq!(
            provider.account_status(),
            AccountStatus::Connected {
                display_name: "Local Library".into(),
            }
        );
    }

    #[tokio::test]
    async fn scan_directory_indexes_fixture_wavs_and_m3u8_playlist() {
        let tmp = tempdir().expect("create temp directory");
        let written = write_fixture_library(tmp.path(), 5).expect("write fixture library");
        assert_eq!(written.len(), 5);

        let provider = LocalProvider::new_default();
        let scanned = provider
            .scan_directory(tmp.path())
            .expect("scan_directory should succeed");
        assert_eq!(scanned, 5);
        assert_eq!(provider.track_count(), 5);
        assert_eq!(provider.playlist_count(), 1);

        let page = provider
            .library_tracks(PageRequest::new(10))
            .await
            .expect("list scanned tracks");
        assert_eq!(page.len(), 5);
        assert_eq!(page.total, Some(5));
        assert_eq!(page.next_cursor, None);

        for track in &page.items {
            assert_eq!(track.id.provider, ProviderId::Local);
            assert_eq!(track.duration_ms, 250);
            assert!(matches!(track.sample_rate_hz, Some(44_100) | Some(48_000)));
            assert!(track.codec.is_some());

            let source = provider
                .resolve_playback(&track.id)
                .await
                .expect("resolve_playback should find scanned track");
            match source {
                PlaybackSource::NativeFile { path } => {
                    assert!(
                        Path::new(&path).is_file(),
                        "resolved native path must exist on disk: {path}"
                    );
                }
                other => panic!("expected NativeFile, got {other:?}"),
            }
        }

        let playlists = provider
            .playlists(PageRequest::new(10))
            .await
            .expect("list scanned playlists");
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists.items[0].name, "playlist");
        assert_eq!(playlists.items[0].track_count, 5);
        assert_eq!(playlists.items[0].tracks.len(), 5);
        assert!(playlists.items[0].editable);

        // Rescanning the same directory must not duplicate tracks or playlists.
        let rescanned = provider
            .scan_directory(tmp.path())
            .expect("rescan should succeed");
        assert_eq!(rescanned, 5);
        assert_eq!(provider.track_count(), 5);
        assert_eq!(provider.playlist_count(), 1);
    }

    #[tokio::test]
    async fn scan_directory_blocks_m3u_path_traversal_and_handles_fallback_extensions() {
        let tmp = tempdir().expect("create temp directory");
        let _ = write_fixture_library(tmp.path(), 2).expect("write fixture wavs");

        // Add nested unsupported-to-decode stub files to verify extension scanning & fallback.
        let nested_dir = tmp.path().join("Alpine Ensemble").join("Winter Sketches");
        std::fs::create_dir_all(&nested_dir).expect("create nested dir");
        std::fs::write(nested_dir.join("01_Quiet_Drift.opus"), b"not-real-opus")
            .expect("write stub opus");

        // Write a malicious playlist attempting traversal and absolute escape.
        let evil_m3u = tmp.path().join("evil.m3u8");
        std::fs::write(
            &evil_m3u,
            "#EXTM3U\n\
             #EXTINF:1,Safe Track\n\
             track_0001.wav\n\
             #EXTINF:1,Traversal Attack\n\
             ../../etc/passwd\n\
             #EXTINF:1,Absolute Escape\n\
             /etc/passwd\n\
             #EXTINF:1,Remote Stream Ignored\n\
             https://example.org/stream.mp3\n",
        )
        .expect("write evil m3u8");

        let provider = LocalProvider::new_default();
        let scanned = provider
            .scan_directory(tmp.path())
            .expect("scan should succeed");
        assert_eq!(scanned, 3); // 2 wav + 1 stub opus

        // Verify fallback metadata extracted filename stem & directory hierarchy.
        let search = provider
            .search("01_quiet_drift", PageRequest::new(10))
            .await
            .expect("search fallback track");
        assert_eq!(search.tracks.len(), 1);
        let fallback_track = &search.tracks.items[0];
        assert_eq!(fallback_track.title, "01_Quiet_Drift");
        assert_eq!(fallback_track.artist, "Alpine Ensemble");
        assert_eq!(fallback_track.album, "Winter Sketches");
        assert_eq!(fallback_track.codec.as_deref(), Some("OPUS"));

        // Verify evil.m3u8 kept only the single safe track inside root.
        let playlists = provider
            .playlists(PageRequest::new(10))
            .await
            .expect("list playlists");
        let evil_pl = playlists
            .items
            .iter()
            .find(|pl| pl.name == "evil")
            .expect("evil playlist should be imported with only safe entries");
        assert_eq!(evil_pl.track_count, 1);
        assert_eq!(evil_pl.tracks.len(), 1);
        assert!(evil_pl.tracks[0].id.opaque_id.ends_with("track_0001.wav"));
    }

    #[tokio::test]
    async fn ten_thousand_track_search_is_fast_case_insensitive_and_paginated() {
        let account = AccountId::local_default();
        let tracks = generate_deterministic_tracks(ProviderId::Local, &account, 10_000);
        let sample_artist = tracks[4_321].artist.clone();
        let sample_album = tracks[7_890].album.clone();
        let sample_title = tracks[1_234].title.clone();

        let provider = LocalProvider::with_tracks(tracks);
        assert_eq!(provider.track_count(), 10_000);

        // Warm-up + timed search across 10,000 tracks (expected <1ms release, <5ms debug).
        let started = Instant::now();
        let res_artist = provider
            .search(&sample_artist.to_uppercase(), PageRequest::new(50))
            .await
            .expect("artist search should succeed");
        let elapsed = started.elapsed();

        assert!(
            !res_artist.tracks.is_empty(),
            "case-insensitive artist search must match"
        );
        assert!(
            res_artist
                .artists
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case(&sample_artist)),
            "matching artist summary must be returned"
        );
        assert!(
            elapsed.as_millis() < 50,
            "10,000-track search must complete well under budget, took {}ms",
            elapsed.as_millis()
        );

        let res_album = provider
            .search(&sample_album.to_lowercase(), PageRequest::new(25))
            .await
            .expect("album search should succeed");
        assert!(!res_album.tracks.is_empty());
        assert!(res_album
            .albums
            .iter()
            .any(|a| a.title.eq_ignore_ascii_case(&sample_album)));

        let res_title = provider
            .search(&sample_title.to_lowercase(), PageRequest::new(25))
            .await
            .expect("title search should succeed");
        assert!(!res_title.tracks.is_empty());

        // Verify numeric offset cursor pagination over library_tracks.
        let p1 = provider
            .library_tracks(PageRequest::new(100))
            .await
            .expect("page 1");
        assert_eq!(p1.len(), 100);
        assert_eq!(p1.total, Some(10_000));
        assert_eq!(p1.next_cursor.as_deref(), Some("100"));

        let p2 = provider
            .library_tracks(PageRequest::with_cursor("100", 100))
            .await
            .expect("page 2");
        assert_eq!(p2.len(), 100);
        assert_eq!(p2.next_cursor.as_deref(), Some("200"));
        assert_ne!(p1.items[0].id, p2.items[0].id);
    }

    #[tokio::test]
    async fn resolve_playback_and_pagination_validate_inputs() {
        let provider = LocalProvider::new_default();

        // Missing track in local library
        let missing = TrackRef::local("/nonexistent/song.flac");
        assert!(matches!(
            provider.resolve_playback(&missing).await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Wrong provider id
        let wrong_provider =
            TrackRef::new(ProviderId::Radio, AccountId::local_default(), "station");
        assert!(matches!(
            provider.resolve_playback(&wrong_provider).await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Non-numeric pagination cursor
        assert!(matches!(
            provider
                .library_tracks(PageRequest::with_cursor("not-a-number", 10))
                .await,
            Err(ProviderError::InvalidInput(_))
        ));

        // Non-existent directory scan
        assert!(matches!(
            provider.scan_directory(Path::new("/definitely/missing/music/dir")),
            Err(ProviderError::InvalidInput(_))
        ));
    }
}
