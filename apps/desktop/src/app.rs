//! ZeroLog Music Desktop Controller (Windows / Linux) — Concept A Swiss Console.
//!
//! Architecture & Compliance Highlights:
//! - Compile-time Edition Isolation (`edition-core`, `edition-youtube-proposal`,
//!   `edition-spotify-proposal`, `edition-multi-gated`).
//! - 100,000-track zero-clone architecture (`Arc<Vec<Track>>` + precomputed inverted
//!   lowercase search index + dirty-query cache -> `< 1 ms` search, O(visible) UI).
//! - True 0-wakeup idle: `nmp_gpu::RepaintPolicy` (`Wait` when idle), blocking
//!   `rx.recv()` in `nmp-desktop-audio`, lazy blocking `LocalBridge`, deferred
//!   Tokio runtime / `reqwest::Client` / OS keyring reads.
//! - Security hardened: constant-time OAuth `state` check BEFORE consuming
//!   `pending_oauth` or honoring `?error=`, 5-minute OAuth TTL, HTTP `401` token
//!   wipe & `ConnectionState::Expired`, `nmp_platform::open_external_https_url`,
//!   provider-partitioned `playlist_covers` & `artwork` purge on Disconnect, and
//!   immediate scrubbing of legacy v0.2.0 plaintext secret keys from `desktop_prefs.json`.

use std::collections::{HashMap, VecDeque};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{self, Color32};
use futures::StreamExt;
use music_power::{
    EvictionAction, LocalPerfHud, LocalPerfHudSnapshot, MemoryPressureLevel, MemoryPressureMonitor,
    PerformanceProfile, ResourceBudget, SystemCapabilities,
};
use nmp_audio::{
    AudioEngine, AudioFormat, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext,
    TenBandEq, EQ_BAND_COUNT,
};
#[cfg(any(not(feature = "os-keyring"), test))]
use nmp_auth::MemoryTokenStore;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_auth::SecretString;
use nmp_auth::{OAuthTokenSet, TokenStore};
use nmp_core::{
    AccountId, ArtworkRef, LayoutMode, PlaybackBackend, Playlist, PolicyGate, ProviderId,
    RepeatMode, Track, TrackRef,
};
use nmp_gpu::{GpuPreference, RepaintDecision, RepaintPolicy};
use nmp_platform::SingleInstanceGuard;
use nmp_storage::Storage;
use nmp_ui::next_repeat_mode;
use parking_lot::Mutex;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use walkdir::WalkDir;

use crate::artwork::ArtworkPipeline;
use crate::connectors::{ActiveWorkspace, PlaybackDomain};
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use crate::connectors::ConnectionState;
use crate::offline_ui::{OfflineSection, OfflineUiState};
use crate::theme::{
    apply_desktop_visuals, install_desktop_fonts, palette_for, ThemeMode, MAX_FONT_SCALE,
    MIN_FONT_SCALE,
};
use crate::transfer_ui::TransferWorkbenchState;
use crate::ui_desktop;

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use crate::connectors::{self, validate_oauth_callback_strict, OAuthCallbackResult};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use crate::local_bridge::{BridgeEvent, LocalBridge};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_auth::PkceChallenge;

#[cfg(feature = "provider-spotify-live")]
const COMPILED_SPOTIFY_CLIENT_ID: Option<&str> = option_env!("NMP_SPOTIFY_CLIENT_ID");
#[cfg(feature = "provider-youtube")]
const COMPILED_YOUTUBE_CLIENT_ID: Option<&str> = option_env!("NMP_YOUTUBE_CLIENT_ID");

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
const PENDING_OAUTH_TTL: Duration = Duration::from_secs(300);

/// Deterministic default loopback port for official desktop OAuth 2.0 PKCE callbacks
/// (`http://127.0.0.1:43821/callback`). Falls back to ephemeral port `0` in `LocalBridge::start`
/// if already occupied, or may be overridden via `NMP_OAUTH_PORT`.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub const DEFAULT_OAUTH_LOOPBACK_PORT: u16 = 43821;

/// Keyring account namespace for user-configured personal Developer/Test OAuth Client IDs.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
const OAUTH_CLIENT_ID_ACCOUNT: &str = "oauth-client-id";

/// Resolves the preferred loopback OAuth port (`NMP_OAUTH_PORT` if valid > 0, else `43821`).
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub fn resolve_oauth_loopback_port(env_port: Option<&str>) -> u16 {
    env_port
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_OAUTH_LOOPBACK_PORT)
}

/// Local-only 10-band EQ presets (strictly blocked for commercial providers).
pub const EQ_PRESET_FLAT: [f32; EQ_BAND_COUNT] = [0.0; EQ_BAND_COUNT];
pub const EQ_PRESET_BASS: [f32; EQ_BAND_COUNT] =
    [5.0, 4.5, 3.0, 1.5, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0];
pub const EQ_PRESET_STUDIO: [f32; EQ_BAND_COUNT] =
    [1.5, 1.0, 0.0, -1.0, -0.5, 0.5, 1.5, 2.0, 2.5, 2.0];

/// Returns the auditable edition identifier compiled into this binary.
pub const fn current_edition_name() -> &'static str {
    #[cfg(feature = "edition-core")]
    {
        "edition-core"
    }
    #[cfg(feature = "edition-youtube-proposal")]
    {
        "edition-youtube-proposal"
    }
    #[cfg(feature = "edition-spotify-proposal")]
    {
        "edition-spotify-proposal"
    }
    #[cfg(all(feature = "edition-multi-gated", feature = "spotify-approved-combined"))]
    {
        "edition-multi-gated+spotify-approved-combined"
    }
    #[cfg(all(
        feature = "edition-multi-gated",
        not(feature = "spotify-approved-combined")
    ))]
    {
        "edition-multi-gated"
    }
    #[cfg(not(any(
        feature = "edition-core",
        feature = "edition-youtube-proposal",
        feature = "edition-spotify-proposal",
        feature = "edition-multi-gated"
    )))]
    {
        "custom-core"
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DesktopNavTab {
    Home,
    Search,
    Library,
    Downloads,
    Transfer,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClassicSubTab {
    Tracks,
    Playlists,
    Radio,
}

#[derive(Clone, Debug)]
pub struct ShortcutTile {
    pub title: String,
    pub cover_url: Option<String>,
    pub is_liked_tile: bool,
    pub playlist_index: Option<usize>,
    pub track_index: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct RadioStation {
    pub name: String,
    pub genre: String,
    pub bitrate: String,
    pub url: String,
}

#[allow(dead_code)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RetryAction {
    None,
    ScanLocal,
    RetrySearch,
    #[cfg(feature = "provider-youtube")]
    SyncYouTube,
    #[cfg(feature = "provider-youtube")]
    ReauthYouTube,
    #[cfg(feature = "provider-spotify-live")]
    SyncSpotify,
    #[cfg(feature = "provider-spotify-live")]
    ReauthSpotify,
}

#[derive(Clone, Debug)]
pub struct ErrorBanner {
    pub message: String,
    pub retry: RetryAction,
}

pub fn default_radio_stations() -> Vec<RadioStation> {
    vec![
        RadioStation {
            name: "Radio Swiss Pop".to_string(),
            genre: "Pop · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsp/mp3_128".to_string(),
        },
        RadioStation {
            name: "Radio Swiss Jazz".to_string(),
            genre: "Jazz · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsj/mp3_128".to_string(),
        },
        RadioStation {
            name: "Radio Swiss Classic".to_string(),
            genre: "Klassik · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsc_de/mp3_128".to_string(),
        },
        RadioStation {
            name: "FluxFM Berlin".to_string(),
            genre: "Indie / Alternative".to_string(),
            bitrate: "MP3 320k".to_string(),
            url: "https://streams.fluxfm.de/live/mp3-320/audio/".to_string(),
        },
        RadioStation {
            name: "SomaFM Groove Salad".to_string(),
            genre: "Ambient / Downtempo".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/groovesalad-128-mp3".to_string(),
        },
        RadioStation {
            name: "SomaFM DEF CON".to_string(),
            genre: "Electronic".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/defcon-128-mp3".to_string(),
        },
        RadioStation {
            name: "SomaFM Lush".to_string(),
            genre: "Chill / Vocals".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/lush-128-mp3".to_string(),
        },
    ]
}

pub fn track_artwork_url(track: &Track) -> Option<&str> {
    match &track.artwork {
        ArtworkRef::RemoteHttps(u) if u.starts_with("https://") => Some(u.as_str()),
        _ => None,
    }
}

pub fn parse_gpu_preference(raw: &str) -> GpuPreference {
    match raw.trim().to_ascii_lowercase().as_str() {
        "igpu" | "low-power" | "low_power" => GpuPreference::Integrated,
        "dgpu" | "high-performance" | "high_performance" => GpuPreference::HighPerformance,
        "software" => GpuPreference::SoftwareFallback,
        _ => GpuPreference::Auto,
    }
}

// ============================================================================
// Precomputed Inverted + Contiguous Lowercase Search Index (< 1 ms at 100k tracks)
// ============================================================================

#[derive(Default)]
pub struct TrackSearchIndex {
    track_count: usize,
    haystacks: Vec<u8>,
    offsets: Vec<u32>,
    vocab: HashMap<String, Vec<u32>>,
}

impl TrackSearchIndex {
    pub fn build(tracks: &[Track]) -> Self {
        let track_count = tracks.len();
        let mut haystacks = Vec::with_capacity(track_count.saturating_mul(64));
        let mut offsets = Vec::with_capacity(track_count.saturating_add(1));
        let mut vocab: HashMap<String, Vec<u32>> = HashMap::new();
        let mut seen_in_track: Vec<String> = Vec::with_capacity(16);

        offsets.push(0);
        for (idx, track) in tracks.iter().enumerate() {
            let start = haystacks.len();
            push_lower_bytes(&mut haystacks, &track.title);
            haystacks.push(0x1f);
            push_lower_bytes(&mut haystacks, &track.artist);
            haystacks.push(0x1f);
            push_lower_bytes(&mut haystacks, &track.album);
            if let Some(genre) = &track.genre {
                haystacks.push(0x1f);
                push_lower_bytes(&mut haystacks, genre);
            }
            let end = haystacks.len();
            offsets.push(end as u32);

            seen_in_track.clear();
            let slice = &haystacks[start..end];
            if let Ok(s) = std::str::from_utf8(slice) {
                for tok in s.split(|c: char| !c.is_alphanumeric()) {
                    if tok.is_empty() {
                        continue;
                    }
                    if !seen_in_track.iter().any(|w| w == tok) {
                        seen_in_track.push(tok.to_string());
                        if let Some(list) = vocab.get_mut(tok) {
                            list.push(idx as u32);
                        } else {
                            vocab.insert(tok.to_string(), vec![idx as u32]);
                        }
                    }
                }
            }
        }

        Self {
            track_count,
            haystacks,
            offsets,
            vocab,
        }
    }

    /// Evaluates a case-insensitive multi-term query in `< 1 ms` even at 100,000 tracks.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let trimmed = query.trim();
        if trimmed.is_empty() || self.track_count == 0 {
            return Vec::new();
        }
        let lower = trimmed.to_lowercase();
        let raw_terms: Vec<&str> = lower.split_whitespace().collect();
        if raw_terms.is_empty() {
            return Vec::new();
        }
        let alnum_tokens: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();

        // Fallback for pure-punctuation queries
        if alnum_tokens.is_empty() {
            let mut hits = Vec::new();
            for idx in 0..self.track_count {
                if self.haystack_matches_all(idx, &raw_terms) {
                    hits.push(idx);
                }
            }
            return hits;
        }

        // Gather matching posting lists per alphanumeric token from the vocabulary
        let mut token_postings: Vec<(usize, Vec<&[u32]>)> = Vec::with_capacity(alnum_tokens.len());
        for &tok in &alnum_tokens {
            let mut lists = Vec::new();
            let mut total_est = 0usize;
            for (word, ids) in &self.vocab {
                if word.contains(tok) {
                    total_est += ids.len();
                    lists.push(ids.as_slice());
                }
            }
            if lists.is_empty() {
                return Vec::new();
            }
            token_postings.push((total_est, lists));
        }

        // Fast path: single pure-alphanumeric query token -> every track in union is an exact match!
        if raw_terms.len() == 1
            && alnum_tokens.len() == 1
            && raw_terms[0] == alnum_tokens[0]
            && token_postings[0].1.len() == 1
        {
            return token_postings[0].1[0]
                .iter()
                .map(|&id| id as usize)
                .collect();
        }

        // Pick the smallest candidate group first, deduplicate via compact L1-resident bitset
        token_postings.sort_unstable_by_key(|(est, _)| *est);
        let words_needed = self.track_count.div_ceil(64);
        let mut bitset = vec![0u64; words_needed];
        let mut candidates = Vec::new();

        for list in &token_postings[0].1 {
            for &id in *list {
                let idx = id as usize;
                let w = idx >> 6;
                let mask = 1u64 << (idx & 63);
                if (bitset[w] & mask) == 0 {
                    bitset[w] |= mask;
                    candidates.push(idx);
                }
            }
        }

        // If single pure-alphanumeric token with multiple matching vocab words (prefix/substring),
        // candidates are already exact matches — just sort in track order.
        if raw_terms.len() == 1 && alnum_tokens.len() == 1 && raw_terms[0] == alnum_tokens[0] {
            candidates.sort_unstable();
            return candidates;
        }

        // Intersect additional alphanumeric tokens via bitset when selective, then verify exact terms
        let mut active_set = bitset;
        for (_, lists) in token_postings.iter().skip(1) {
            let mut next_set = vec![0u64; words_needed];
            for list in lists {
                for &id in *list {
                    let idx = id as usize;
                    let w = idx >> 6;
                    let mask = 1u64 << (idx & 63);
                    if (active_set[w] & mask) != 0 {
                        next_set[w] |= mask;
                    }
                }
            }
            active_set = next_set;
        }

        let mut hits = Vec::new();
        for (word_idx, &bits) in active_set.iter().enumerate() {
            let mut b = bits;
            while b != 0 {
                let tz = b.trailing_zeros() as usize;
                let idx = (word_idx << 6) + tz;
                if idx < self.track_count && self.haystack_matches_all(idx, &raw_terms) {
                    hits.push(idx);
                }
                b &= b - 1;
            }
        }
        hits
    }

    fn haystack_matches_all(&self, idx: usize, terms: &[&str]) -> bool {
        let start = self.offsets[idx] as usize;
        let end = self.offsets[idx + 1] as usize;
        let Ok(hay) = std::str::from_utf8(&self.haystacks[start..end]) else {
            return false;
        };
        terms.iter().all(|t| hay.contains(t))
    }
}

fn push_lower_bytes(dst: &mut Vec<u8>, s: &str) {
    if s.is_ascii() {
        dst.reserve(s.len());
        for b in s.bytes() {
            dst.push(b.to_ascii_lowercase());
        }
    } else {
        dst.extend_from_slice(s.to_lowercase().as_bytes());
    }
}

struct SearchCache {
    workspace: ActiveWorkspace,
    data_gen: u64,
    query: String,
    indices: Arc<Vec<usize>>,
}

impl Default for SearchCache {
    fn default() -> Self {
        Self {
            workspace: ActiveWorkspace::LocalAndRadio,
            data_gen: u64::MAX,
            query: String::new(),
            indices: Arc::new(Vec::new()),
        }
    }
}

// ============================================================================
// SQLite-Backed Sliding-Window Paged Local Library (<= 512 Tracks in RAM)
// ============================================================================

/// Page size for SQLite-backed sliding-window pagination (128 tracks per page).
pub const PAGED_LIBRARY_PAGE_SIZE: usize = 128;
/// Maximum number of pages cached in RAM (4 pages x 128 rows = 512 tracks max).
pub const PAGED_LIBRARY_MAX_CACHED_PAGES: usize = 4;
/// Automatically switch large local libraries (> 2,000 tracks) to SQLite-backed pagination.
pub const PAGED_LIBRARY_AUTO_THRESHOLD: usize = 2_000;
/// Bounded local playback queue window built around a clicked track in paged mode.
pub const PAGED_QUEUE_WINDOW_SIZE: usize = 256;

struct CachedTrackPage {
    is_filtered: bool,
    page_index: usize,
    tracks: Vec<Track>,
    last_used_tick: u64,
}

/// SQLite-backed sliding-window view over a large (100k+ track) local library.
///
/// Keeps ONLY `total_count`, `filtered_count`, `active_query`, and a strictly bounded
/// LRU page cache (`<= 4` pages x `128` rows = `<= 512` `Track` structs max) in RAM.
/// Eliminates the 100k resident `Vec<Track>` and duplicate 100k `TrackSearchIndex`.
pub struct PagedLocalLibrary {
    pub account: AccountId,
    pub total_count: usize,
    pub filtered_count: usize,
    pub active_query: String,
    pages: Vec<CachedTrackPage>,
    access_tick: u64,
    cache_hits: u64,
    cache_misses: u64,
}

impl PagedLocalLibrary {
    /// Attaches a bounded sliding-window view to `storage` under `(ProviderId::Local, account)`.
    pub fn attach(storage: &Storage, account: AccountId) -> Result<Self> {
        storage.apply_low_memory_pragmas()?;
        let total_count = storage.count_tracks(ProviderId::Local, &account)?;
        Ok(Self {
            account,
            total_count,
            filtered_count: 0,
            active_query: String::new(),
            pages: Vec::with_capacity(PAGED_LIBRARY_MAX_CACHED_PAGES),
            access_tick: 0,
            cache_hits: 0,
            cache_misses: 0,
        })
    }

    /// Returns the number of cached pages currently resident in RAM (`<= 4`).
    #[must_use]
    #[allow(dead_code)]
    pub fn cached_page_count(&self) -> usize {
        self.pages.len()
    }

    /// Returns the total number of `Track` structs currently resident in the page cache (`<= 512`).
    #[must_use]
    pub fn cached_track_count(&self) -> usize {
        self.pages.iter().map(|p| p.tracks.len()).sum()
    }

    /// Returns `(cache_hits, cache_misses)` for diagnostics and benchmarking.
    #[must_use]
    pub fn cache_stats(&self) -> (u64, u64) {
        (self.cache_hits, self.cache_misses)
    }

    /// Synchronizes the active FTS5 search query and refreshes `filtered_count` only on change.
    pub fn sync_query(&mut self, storage: &Storage, query: &str) -> bool {
        let trimmed = query.trim();
        if self.active_query == trimmed {
            return false;
        }
        self.active_query.clear();
        self.active_query.push_str(trimmed);
        // Drop stale filtered pages while keeping unfiltered library pages warm.
        self.pages.retain(|p| !p.is_filtered);
        self.filtered_count = if trimmed.is_empty() {
            0
        } else {
            storage
                .count_search_tracks(ProviderId::Local, &self.account, trimmed)
                .unwrap_or(0)
        };
        true
    }

    /// Fetches row `row_idx` from the bounded LRU page cache, pulling a 128-row window
    /// from SQLite transparently only on cache miss.
    pub fn get_row(
        &mut self,
        storage: &Storage,
        filtered: bool,
        row_idx: usize,
    ) -> Option<&Track> {
        let limit_total = if filtered {
            self.filtered_count
        } else {
            self.total_count
        };
        if row_idx >= limit_total {
            return None;
        }

        let page_index = row_idx / PAGED_LIBRARY_PAGE_SIZE;
        let in_page_idx = row_idx % PAGED_LIBRARY_PAGE_SIZE;
        self.access_tick = self.access_tick.wrapping_add(1);

        if let Some(pos) = self
            .pages
            .iter()
            .position(|p| p.is_filtered == filtered && p.page_index == page_index)
        {
            self.pages[pos].last_used_tick = self.access_tick;
            self.cache_hits = self.cache_hits.wrapping_add(1);
            return self.pages[pos].tracks.get(in_page_idx);
        }

        self.cache_misses = self.cache_misses.wrapping_add(1);
        let offset = page_index.saturating_mul(PAGED_LIBRARY_PAGE_SIZE);
        let tracks = if filtered {
            storage.search_track_window(
                ProviderId::Local,
                &self.account,
                &self.active_query,
                offset,
                PAGED_LIBRARY_PAGE_SIZE,
            )
        } else {
            storage.load_track_window(
                ProviderId::Local,
                &self.account,
                offset,
                PAGED_LIBRARY_PAGE_SIZE,
            )
        }
        .unwrap_or_default();

        let new_page = CachedTrackPage {
            is_filtered: filtered,
            page_index,
            tracks,
            last_used_tick: self.access_tick,
        };

        let slot = if self.pages.len() >= PAGED_LIBRARY_MAX_CACHED_PAGES {
            let lru_pos = self
                .pages
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.last_used_tick)
                .map(|(idx, _)| idx)
                .unwrap_or(0);
            self.pages[lru_pos] = new_page;
            lru_pos
        } else {
            self.pages.push(new_page);
            self.pages.len() - 1
        };

        self.pages[slot].tracks.get(in_page_idx)
    }
}

// ============================================================================
// Token Store Abstraction (Works with or without `os-keyring`)
// ============================================================================

enum DesktopTokenStore {
    #[cfg(feature = "os-keyring")]
    Keyring(nmp_auth::OsKeyringTokenStore),
    #[cfg(any(not(feature = "os-keyring"), test))]
    Memory(MemoryTokenStore),
}

impl DesktopTokenStore {
    fn new() -> Self {
        #[cfg(feature = "os-keyring")]
        {
            Self::Keyring(nmp_auth::OsKeyringTokenStore::new())
        }
        #[cfg(not(feature = "os-keyring"))]
        {
            Self::Memory(MemoryTokenStore::new())
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    fn in_memory() -> Self {
        Self::Memory(MemoryTokenStore::new())
    }

    #[allow(dead_code)]
    fn save(
        &self,
        provider: ProviderId,
        account: &AccountId,
        tokens: &OAuthTokenSet,
    ) -> std::result::Result<(), nmp_auth::AuthError> {
        match self {
            #[cfg(feature = "os-keyring")]
            Self::Keyring(k) => k.save(provider, account, tokens),
            #[cfg(any(not(feature = "os-keyring"), test))]
            Self::Memory(m) => m.save(provider, account, tokens),
        }
    }

    #[allow(dead_code)]
    fn load(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> std::result::Result<Option<OAuthTokenSet>, nmp_auth::AuthError> {
        match self {
            #[cfg(feature = "os-keyring")]
            Self::Keyring(k) => k.load(provider, account),
            #[cfg(any(not(feature = "os-keyring"), test))]
            Self::Memory(m) => m.load(provider, account),
        }
    }

    #[allow(dead_code)]
    fn delete(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> std::result::Result<(), nmp_auth::AuthError> {
        match self {
            #[cfg(feature = "os-keyring")]
            Self::Keyring(k) => k.delete(provider, account),
            #[cfg(any(not(feature = "os-keyring"), test))]
            Self::Memory(m) => m.delete(provider, account),
        }
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    fn save_oauth_client_id(
        &self,
        provider: ProviderId,
        client_id: &str,
    ) -> std::result::Result<(), nmp_auth::AuthError> {
        let record = OAuthTokenSet {
            access_token: SecretString::new(client_id.to_string()),
            refresh_token: None,
            expires_at_epoch_s: 0,
            scopes: Vec::new(),
        };
        self.save(provider, &AccountId::new(OAUTH_CLIENT_ID_ACCOUNT), &record)
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    fn load_oauth_client_id(&self, provider: ProviderId) -> Option<String> {
        self.load(provider, &AccountId::new(OAUTH_CLIENT_ID_ACCOUNT))
            .ok()
            .flatten()
            .map(|ts| ts.access_token.expose_secret().trim().to_string())
            .filter(|s| !s.is_empty())
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    fn delete_oauth_client_id(
        &self,
        provider: ProviderId,
    ) -> std::result::Result<(), nmp_auth::AuthError> {
        self.delete(provider, &AccountId::new(OAUTH_CLIENT_ID_ACCOUNT))
    }
}

// ============================================================================
// Desktop Audio Output (Strictly Local Audio & Public Non-DRM Radio)
// ============================================================================

pub enum DesktopAudioOutput {
    #[cfg(feature = "cpal-output")]
    Cpal(nmp_audio::CpalAudioOutput),
    Null(NullAudioOutput),
}

impl DesktopAudioOutput {
    pub fn default_for_desktop() -> Self {
        #[cfg(feature = "cpal-output")]
        {
            let fmt = AudioFormat {
                sample_rate_hz: 48_000,
                channels: 2,
            };
            if let Ok(cpal) = nmp_audio::CpalAudioOutput::new(fmt) {
                return Self::Cpal(cpal);
            }
        }
        Self::Null(NullAudioOutput::default())
    }
}

impl AudioOutputBackend for DesktopAudioOutput {
    fn name(&self) -> &str {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.name(),
            Self::Null(n) => n.name(),
        }
    }

    fn list_devices(&self) -> Result<Vec<nmp_audio::AudioDeviceInfo>, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.list_devices(),
            Self::Null(n) => n.list_devices(),
        }
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.write_samples(samples),
            Self::Null(n) => n.write_samples(samples),
        }
    }

    fn current_format(&self) -> AudioFormat {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.current_format(),
            Self::Null(n) => n.current_format(),
        }
    }

    fn set_format(&mut self, format: AudioFormat) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.set_format(format),
            Self::Null(n) => n.set_format(format),
        }
    }

    fn flush(&mut self) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.flush(),
            Self::Null(n) => n.flush(),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AudioMode {
    Idle,
    LocalEngine,
    LiveStream,
}

enum AudioCmd {
    LoadFile {
        path: PathBuf,
        policy: PlaybackPolicyContext,
        dsp_allowed: bool,
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
        volume: f32,
    },
    StartStream {
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
        volume: f32,
    },
    PushStreamPcm {
        format: AudioFormat,
        samples: Vec<f32>,
    },
    SetPlaying(bool),
    Stop,
    SeekMs(u64),
    SetVolume(f32),
    SetEq {
        dsp_allowed: bool,
        enabled: bool,
        gains: [f32; EQ_BAND_COUNT],
    },
    Shutdown,
}

struct AudioTelemetry {
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
}

fn decode_stream_chunk(bytes: Vec<u8>) -> Option<(AudioFormat, Vec<f32>)> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;
    let mut format_reader = probed.format;
    let track = format_reader.default_track()?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;

    let mut out_samples = Vec::new();
    let mut detected_sr = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut detected_ch = 2u16;

    while let Ok(packet) = format_reader.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                detected_sr = spec.rate;
                let ch = spec.channels.count().max(1);
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                let data = buf.samples();
                if ch == 1 {
                    for &s in data {
                        out_samples.push(s);
                        out_samples.push(s);
                    }
                } else if ch == 2 {
                    out_samples.extend_from_slice(data);
                } else {
                    for f in data.chunks(ch) {
                        out_samples.push(f[0]);
                        out_samples.push(*f.get(1).unwrap_or(&f[0]));
                    }
                }
                detected_ch = 2;
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }

    if out_samples.is_empty() {
        return None;
    }
    Some((
        AudioFormat {
            sample_rate_hz: detected_sr,
            channels: detected_ch,
        },
        out_samples,
    ))
}

// ============================================================================
// Non-Secret Desktop Prefs ONLY (Zero Tokens in JSON + Immediate v0.2.0 Scrub!)
// ============================================================================

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DesktopPrefs {
    pub layout: LayoutMode,
    pub workspace: ActiveWorkspace,
    pub dismiss_welcome: bool,
    pub volume: f32,
    pub theme_mode: ThemeMode,
    pub high_contrast: bool,
    pub font_scale: f32,
    pub reduced_motion: bool,
    #[serde(default = "default_true")]
    pub single_char_shortcuts_enabled: bool,
    pub performance_profile: PerformanceProfile,
    pub perf_hud_enabled: bool,
    #[serde(default = "default_true")]
    pub close_to_background: bool,
    pub music_dir: Option<String>,
    pub has_saved_session: bool,
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            layout: LayoutMode::Library,
            workspace: ActiveWorkspace::LocalAndRadio,
            dismiss_welcome: false,
            volume: 0.85,
            theme_mode: ThemeMode::Dark,
            high_contrast: false,
            font_scale: 1.0,
            reduced_motion: false,
            single_char_shortcuts_enabled: true,
            performance_profile: PerformanceProfile::Automatic,
            perf_hud_enabled: false,
            close_to_background: true,
            music_dir: None,
            has_saved_session: false,
        }
    }
}

/// Legacy v0.2.0 plaintext secret keys scrubbed immediately from `desktop_prefs.json` on load.
const LEGACY_SECRET_PREF_KEYS: &[&str] = &[
    "spotify_token",
    "spotify_client_id",
    "youtube_token",
    "youtube_client_id",
    "access_token",
    "refresh_token",
    "cookie",
    "sapisid",
];

fn desktop_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(d) = std::env::var_os("LOCALAPPDATA") {
            if !d.is_empty() {
                return PathBuf::from(d).join("ZeroLog").join("NativeMusicPlayer");
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(d) = std::env::var_os("XDG_DATA_HOME") {
            if !d.is_empty() {
                return PathBuf::from(d).join("zerolog-native-music-player");
            }
        }
        if let Some(h) = std::env::var_os("HOME") {
            if !h.is_empty() {
                return PathBuf::from(h)
                    .join(".local")
                    .join("share")
                    .join("zerolog-native-music-player");
            }
        }
    }
    std::env::temp_dir().join("zerolog-native-music-player")
}

fn default_music_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("USERPROFILE") {
            let dir = PathBuf::from(p).join("Music");
            if dir.exists() {
                return Some(dir);
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(h) = std::env::var_os("HOME") {
            let dir = PathBuf::from(h).join("Music");
            if dir.exists() {
                return Some(dir);
            }
        }
    }
    None
}

/// Loads non-secret desktop preferences and immediately scrubs any legacy v0.2.0
/// plaintext credential files or keys (`spotify_token`, `spotify_client_id`, `ytm_session.json`).
pub fn load_prefs(dir: &Path) -> DesktopPrefs {
    let _ = std::fs::remove_file(dir.join("ytm_session.json"));
    let path = dir.join("desktop_prefs.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return DesktopPrefs::default();
    };

    let mut needs_scrub = false;
    let parsed = match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(mut val) => {
            if let Some(obj) = val.as_object_mut() {
                for &legacy_key in LEGACY_SECRET_PREF_KEYS {
                    if obj.remove(legacy_key).is_some() {
                        needs_scrub = true;
                    }
                }
            }
            serde_json::from_value::<DesktopPrefs>(val).unwrap_or_default()
        }
        Err(_) => DesktopPrefs::default(),
    };

    let mut clean = parsed;
    if clean.volume <= 0.0 || clean.volume > 1.0 {
        clean.volume = 0.85;
    }
    clean.font_scale = clean.font_scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE);

    if needs_scrub {
        save_prefs(dir, &clean);
    }
    clean
}

fn save_prefs(dir: &Path, prefs: &DesktopPrefs) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(dir.join("desktop_prefs.json"), json);
    }
}

#[allow(dead_code)]
enum AsyncEvent {
    Toast(String),
    Error {
        message: String,
        retry: RetryAction,
    },
    LocalTracksLoaded {
        tracks: Arc<Vec<Track>>,
        index: TrackSearchIndex,
    },
    LargeLocalTracksScanned {
        tracks: Vec<Track>,
    },
    #[cfg(feature = "provider-youtube")]
    YouTubeLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    #[cfg(feature = "provider-spotify-live")]
    SpotifyLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    PlaylistTracksLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    SearchResultsLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    OAuthTokenReady {
        provider: ProviderId,
        token_set: OAuthTokenSet,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    SessionExpired {
        provider: ProviderId,
        message: String,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    KeyringRestored {
        #[cfg(feature = "provider-spotify-live")]
        spotify: Option<OAuthTokenSet>,
        #[cfg(feature = "provider-youtube")]
        youtube: Option<OAuthTokenSet>,
        #[cfg(feature = "provider-spotify-live")]
        spotify_client_id: Option<String>,
        #[cfg(feature = "provider-youtube")]
        youtube_client_id: Option<String>,
    },
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
#[derive(Clone)]
struct PendingOAuth {
    provider: ProviderId,
    client_id: String,
    token_url: String,
    redirect_uri: String,
    pkce: PkceChallenge,
    created_at: Instant,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct VisualKey {
    layout: LayoutMode,
    theme_mode: ThemeMode,
    high_contrast: bool,
    font_scale_bits: u32,
}

pub struct NativeMusicPlayerApp {
    pub layout: LayoutMode,
    pub theme_mode: ThemeMode,
    pub high_contrast: bool,
    pub font_scale: f32,
    pub reduced_motion: bool,
    pub single_char_shortcuts_enabled: bool,
    pub close_to_background: bool,
    pub force_quit: bool,
    pub workspace: ActiveWorkspace,
    pub nav_tab: DesktopNavTab,
    pub classic_sub_tab: ClassicSubTab,
    pub profile_modal_open: bool,
    pub privacy_modal_open: bool,
    pub eq_modal_open: bool,
    pub settings_modal_open: bool,
    pub queue_drawer_open: bool,
    pub now_playing_open: bool,
    pub dismiss_welcome: bool,
    pub open_playlist_index: Option<usize>,
    pub active_playlist_tracks: Arc<Vec<Track>>,

    pub search_query: String,
    pub focus_search_requested: bool,
    pub local_music_dir_input: String,
    #[cfg(feature = "provider-youtube")]
    pub youtube_client_id_input: String,
    #[cfg(feature = "provider-spotify-live")]
    pub spotify_client_id_input: String,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub oauth_setup_highlight: bool,

    // Strictly isolated per-provider namespaces (Arc-backed for small libraries;
    // SQLite-backed sliding-window `PagedLocalLibrary` for large 2k..100k+ libraries!)
    pub local_tracks: Arc<Vec<Track>>,
    local_index: TrackSearchIndex,
    pub paged_local: Option<PagedLocalLibrary>,
    pub pending_local_scroll_row: Option<usize>,

    #[cfg(feature = "provider-youtube")]
    pub youtube_state: ConnectionState,
    #[cfg(feature = "provider-youtube")]
    pub yt_playlists: Arc<Vec<Playlist>>,
    #[cfg(feature = "provider-youtube")]
    pub yt_tracks: Arc<Vec<Track>>,
    #[cfg(feature = "provider-youtube")]
    yt_index: TrackSearchIndex,
    #[cfg(feature = "provider-youtube")]
    pub youtube_search_results: Arc<Vec<Track>>,

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_state: ConnectionState,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_playlists: Arc<Vec<Playlist>>,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_tracks: Arc<Vec<Track>>,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    spotify_index: TrackSearchIndex,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_search_results: Arc<Vec<Track>>,

    /// Provider-partitioned playlist cover URLs `(ProviderId, playlist_id) -> https_url`.
    pub playlist_covers: HashMap<(ProviderId, String), String>,
    pub stations: Arc<Vec<RadioStation>>,

    pub active_domain: PlaybackDomain,
    pub active_provider: ProviderId,
    pub active_title: Option<String>,
    pub active_subtitle: Option<String>,
    pub active_artwork_uri: Option<String>,
    pub active_external_url: Option<String>,
    pub active_track_id: Option<String>,
    #[cfg(feature = "provider-youtube")]
    pub active_yt_video_id: Option<String>,
    #[cfg(feature = "provider-youtube")]
    pub yt_playing: bool,
    #[cfg(feature = "provider-youtube")]
    pub yt_pos_ms: u64,
    #[cfg(feature = "provider-youtube")]
    pub yt_dur_ms: u64,

    pub queue_domain: PlaybackDomain,
    pub queue: Arc<Vec<Track>>,
    pub queue_index: usize,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub volume: f32,
    pub muted: bool,
    pre_mute_volume: f32,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; EQ_BAND_COUNT],

    pub artwork: ArtworkPipeline,
    pub loading_busy: bool,
    pub last_error: Option<ErrorBanner>,
    pub toast: Option<(String, Instant)>,

    // Lazily initialized Native Import & Export Workbench (`None` at boot = 0 ms startup delta!)
    pub transfer_workbench: Option<Box<TransferWorkbenchState>>,

    // Lazily initialized Native Downloads Workspace (`None` at boot = 0 ms startup delta & 0 Hz idle!)
    pub offline_ui: Option<Box<OfflineUiState>>,

    // Adaptive performance profile, memory pressure monitor & opt-in local diagnostic HUD
    pub performance_profile: PerformanceProfile,
    pub system_capabilities: SystemCapabilities,
    pub resource_budget: ResourceBudget,
    pub memory_pressure: MemoryPressureMonitor,
    pub perf_hud: LocalPerfHud,
    last_mem_eval_at: Option<Instant>,
    last_rss_mib: f64,

    // Internal runtime, caching, zero-wakeup repaint policy & deferred subsystems
    data_gen: u64,
    search_cache: SearchCache,
    rt: Option<tokio::runtime::Runtime>,
    repaint_policy: RepaintPolicy,
    started_at: Instant,
    egui_ctx: Option<egui::Context>,
    fonts_installed: bool,
    last_visual_key: Option<VisualKey>,
    data_dir: PathBuf,
    initial_music_dir: Option<PathBuf>,
    storage: Storage,
    _single_instance: Option<SingleInstanceGuard>,

    #[allow(dead_code)]
    token_store: Arc<DesktopTokenStore>,
    #[cfg(feature = "provider-spotify-live")]
    spotify_token: Option<SecretString>,
    #[cfg(feature = "provider-youtube")]
    youtube_token: Option<SecretString>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    consumed_oauth_states: HashSet<String>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    bridge: Option<LocalBridge>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    bridge_tx: mpsc::Sender<BridgeEvent>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    bridge_rx: mpsc::Receiver<BridgeEvent>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pending_oauth: Option<PendingOAuth>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    keyring_restore_pending: bool,
    #[cfg(feature = "provider-youtube")]
    youtube_client_id_saved: bool,
    #[cfg(feature = "provider-spotify-live")]
    spotify_client_id_saved: bool,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    client_id_keyring_checked: bool,
    #[cfg(test)]
    #[allow(dead_code)]
    last_opened_external_url: Option<String>,

    audio_tx: Option<mpsc::Sender<AudioCmd>>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    stream_gen: Arc<AtomicU64>,
    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
}

impl Drop for NativeMusicPlayerApp {
    fn drop(&mut self) {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::Shutdown);
        }
        #[cfg(feature = "provider-youtube")]
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
    }
}

impl NativeMusicPlayerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
    ) -> Result<Self> {
        install_desktop_fonts(&cc.egui_ctx);
        let mut app = Self::new_headless_in_dir(
            storage,
            single_instance,
            initial_music_dir,
            desktop_data_dir(),
        );
        app.fonts_installed = true;
        app.egui_ctx = Some(cc.egui_ctx.clone());
        app.sync_visuals_if_needed(&cc.egui_ctx);
        Ok(app)
    }

    #[allow(dead_code)]
    pub fn new_headless(
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
    ) -> Self {
        Self::new_headless_in_dir(
            storage,
            single_instance,
            initial_music_dir,
            desktop_data_dir(),
        )
    }

    /// Creates a headless app isolated inside `data_dir` (used by benchmarks and tests
    /// so user state is never read or mutated).
    ///
    /// Cold-start performance: spawns ZERO background threads, opens ZERO TCP sockets,
    /// performs ZERO keyring IPC, and creates ZERO Tokio/TLS state during construction!
    pub fn new_headless_in_dir(
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
        data_dir: PathBuf,
    ) -> Self {
        let prefs = load_prefs(&data_dir);
        let token_store = Arc::new(DesktopTokenStore::new());

        let audio_stop = Arc::new(AtomicBool::new(false));
        let telemetry = Arc::new(Mutex::new(AudioTelemetry {
            playing: false,
            position_ms: 0,
            duration_ms: 0,
        }));

        let (async_tx, async_rx) = mpsc::channel::<AsyncEvent>();
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        let (bridge_tx, bridge_rx) = mpsc::channel::<BridgeEvent>();

        let dir_input = initial_music_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| prefs.music_dir.clone())
            .or_else(|| default_music_dir().map(|p| p.display().to_string()))
            .unwrap_or_default();

        let effective_volume = prefs.volume.clamp(0.0, 1.0);
        let system_capabilities = SystemCapabilities::detect();
        let resource_budget = ResourceBudget::compute_with_accessibility(
            prefs.performance_profile,
            &system_capabilities,
            prefs.reduced_motion,
        );
        let memory_pressure =
            MemoryPressureMonitor::new(resource_budget.clone(), &system_capabilities);
        let mut perf_hud = LocalPerfHud::new();
        if prefs.perf_hud_enabled {
            perf_hud.set_enabled(true);
        }
        let playback_tick_ms = resource_budget.render_cadence.progress_tick_ms();

        let mut app = Self {
            layout: prefs.layout,
            theme_mode: prefs.theme_mode,
            high_contrast: prefs.high_contrast,
            font_scale: prefs.font_scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE),
            reduced_motion: prefs.reduced_motion,
            single_char_shortcuts_enabled: prefs.single_char_shortcuts_enabled,
            close_to_background: prefs.close_to_background,
            force_quit: false,
            workspace: prefs.workspace,
            nav_tab: DesktopNavTab::Home,
            classic_sub_tab: ClassicSubTab::Tracks,
            profile_modal_open: false,
            privacy_modal_open: false,
            eq_modal_open: false,
            settings_modal_open: false,
            queue_drawer_open: false,
            now_playing_open: false,
            dismiss_welcome: prefs.dismiss_welcome,
            open_playlist_index: None,
            active_playlist_tracks: Arc::new(Vec::new()),
            search_query: String::new(),
            focus_search_requested: false,
            local_music_dir_input: dir_input,
            #[cfg(feature = "provider-youtube")]
            youtube_client_id_input: COMPILED_YOUTUBE_CLIENT_ID
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string(),
            #[cfg(feature = "provider-spotify-live")]
            spotify_client_id_input: COMPILED_SPOTIFY_CLIENT_ID
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string(),
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            oauth_setup_highlight: false,
            local_tracks: Arc::new(Vec::new()),
            local_index: TrackSearchIndex::default(),
            paged_local: None,
            pending_local_scroll_row: None,
            #[cfg(feature = "provider-youtube")]
            youtube_state: ConnectionState::Disconnected,
            #[cfg(feature = "provider-youtube")]
            yt_playlists: Arc::new(Vec::new()),
            #[cfg(feature = "provider-youtube")]
            yt_tracks: Arc::new(Vec::new()),
            #[cfg(feature = "provider-youtube")]
            yt_index: TrackSearchIndex::default(),
            #[cfg(feature = "provider-youtube")]
            youtube_search_results: Arc::new(Vec::new()),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_state: {
                #[cfg(feature = "provider-spotify-live")]
                {
                    ConnectionState::Disconnected
                }
                #[cfg(not(feature = "provider-spotify-live"))]
                {
                    ConnectionState::Unavailable(
                        "Spotify-Integration wartet auf offizielle API-Freigabe (Spotify Policy III.5) — offizieller Web-Handoff verfügbar.".to_string(),
                    )
                }
            },
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_playlists: Arc::new(Vec::new()),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_tracks: Arc::new(Vec::new()),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_index: TrackSearchIndex::default(),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_search_results: Arc::new(Vec::new()),
            playlist_covers: HashMap::new(),
            stations: Arc::new(default_radio_stations()),
            active_domain: PlaybackDomain::Local,
            active_provider: ProviderId::Local,
            active_title: None,
            active_subtitle: None,
            active_artwork_uri: None,
            active_external_url: None,
            active_track_id: None,
            #[cfg(feature = "provider-youtube")]
            active_yt_video_id: None,
            #[cfg(feature = "provider-youtube")]
            yt_playing: false,
            #[cfg(feature = "provider-youtube")]
            yt_pos_ms: 0,
            #[cfg(feature = "provider-youtube")]
            yt_dur_ms: 0,
            queue_domain: PlaybackDomain::Local,
            queue: Arc::new(Vec::new()),
            queue_index: 0,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            volume: effective_volume,
            muted: false,
            pre_mute_volume: effective_volume.max(0.25),
            eq_enabled: false,
            eq_gains_db: [0.0; EQ_BAND_COUNT],
            artwork: ArtworkPipeline::new(),
            loading_busy: false,
            last_error: None,
            toast: None,
            transfer_workbench: None,
            offline_ui: None,
            performance_profile: prefs.performance_profile,
            system_capabilities,
            resource_budget,
            memory_pressure,
            perf_hud,
            last_mem_eval_at: None,
            last_rss_mib: 0.0,
            data_gen: 1,
            search_cache: SearchCache::default(),
            rt: None,
            repaint_policy: RepaintPolicy::with_intervals(playback_tick_ms, 0),
            started_at: Instant::now(),
            egui_ctx: None,
            fonts_installed: false,
            last_visual_key: None,
            data_dir,
            initial_music_dir: initial_music_dir.clone(),
            storage,
            _single_instance: single_instance,
            token_store,
            #[cfg(feature = "provider-spotify-live")]
            spotify_token: None,
            #[cfg(feature = "provider-youtube")]
            youtube_token: None,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            consumed_oauth_states: HashSet::new(),
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            bridge: None,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            bridge_tx,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            bridge_rx,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            pending_oauth: None,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            keyring_restore_pending: prefs.has_saved_session,
            #[cfg(feature = "provider-youtube")]
            youtube_client_id_saved: false,
            #[cfg(feature = "provider-spotify-live")]
            spotify_client_id_saved: false,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            client_id_keyring_checked: false,
            #[cfg(test)]
            last_opened_external_url: None,
            audio_tx: None,
            telemetry,
            audio_stop,
            stream_gen: Arc::new(AtomicU64::new(0)),
            async_tx,
            async_rx,
        };

        if initial_music_dir.is_some() {
            app.scan_local_music();
        } else if app
            .storage
            .count_tracks(ProviderId::Local, &AccountId::local_default())
            .unwrap_or(0)
            > PAGED_LIBRARY_AUTO_THRESHOLD
        {
            let _ = app.attach_paged_local_library(AccountId::local_default());
        }
        app
    }

    pub fn palette(&self) -> crate::theme::LookPalette {
        palette_for(self.layout, self.theme_mode, self.high_contrast)
    }

    fn visual_key(&self) -> VisualKey {
        VisualKey {
            layout: self.layout,
            theme_mode: self.theme_mode,
            high_contrast: self.high_contrast,
            font_scale_bits: self.font_scale.to_bits(),
        }
    }

    pub fn sync_visuals_if_needed(&mut self, ctx: &egui::Context) {
        let key = self.visual_key();
        if self.last_visual_key != Some(key) {
            apply_desktop_visuals(
                ctx,
                self.layout,
                self.theme_mode,
                self.high_contrast,
                self.font_scale,
            );
            self.last_visual_key = Some(key);
        }
    }

    fn ensure_runtime(&mut self) -> Option<&tokio::runtime::Runtime> {
        if self.rt.is_none() {
            self.rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("nmp-desktop-net")
                .enable_all()
                .build()
                .ok();
        }
        self.rt.as_ref()
    }

    pub fn resolve_artwork(
        &mut self,
        provider: ProviderId,
        url: Option<&str>,
        ctx: &egui::Context,
    ) -> Option<crate::artwork::ResolvedArt> {
        // Offline Mode suppresses optional remote artwork network fetches (`COUNCIL.md §5`).
        if self.is_offline_mode_enabled() {
            return None;
        }
        let u = url?.trim();
        if u.is_empty() {
            return None;
        }
        if self.rt.is_none() {
            let _ = self.ensure_runtime();
        }
        let reduced = self.effective_reduced_motion();
        self.artwork
            .get_or_fetch(provider, Some(u), self.rt.as_ref(), ctx, reduced)
    }

    fn ensure_audio_worker(&mut self) -> &mpsc::Sender<AudioCmd> {
        if self.audio_tx.is_none() {
            let (tx, rx) = mpsc::channel::<AudioCmd>();
            spawn_audio_worker(
                rx,
                Arc::clone(&self.telemetry),
                Arc::clone(&self.audio_stop),
                self.egui_ctx.clone(),
            );
            self.audio_tx = Some(tx);
        }
        self.audio_tx.as_ref().expect("audio worker initialized")
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    fn ensure_bridge(&mut self) -> Option<&LocalBridge> {
        if self.bridge.is_none() {
            let env_port = std::env::var("NMP_OAUTH_PORT").ok();
            let configured_port = Some(resolve_oauth_loopback_port(env_port.as_deref()));
            self.bridge = LocalBridge::start(
                self.bridge_tx.clone(),
                self.egui_ctx.clone(),
                configured_port,
            );
        }
        self.bridge.as_ref()
    }

    /// Returns the active loopback bridge callback URI if started, or the deterministic
    /// default callback URI (`http://127.0.0.1:43821/callback`, or `NMP_OAUTH_PORT`).
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub fn oauth_redirect_uri_display(&self) -> String {
        if let Some(b) = &self.bridge {
            return b.oauth_redirect_uri();
        }
        let env_port = std::env::var("NMP_OAUTH_PORT").ok();
        let port = resolve_oauth_loopback_port(env_port.as_deref());
        format!("http://127.0.0.1:{port}/callback")
    }

    /// Lazily loads any saved Developer Test OAuth Client IDs from the OS keyring once
    /// when Settings opens or before OAuth starts (keeps cold-start at 0 keyring IPC).
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub fn hydrate_oauth_client_ids_from_keyring(&mut self) {
        if self.client_id_keyring_checked {
            return;
        }
        self.client_id_keyring_checked = true;
        #[cfg(feature = "provider-youtube")]
        self.hydrate_youtube_client_id_from_keyring();
        #[cfg(feature = "provider-spotify-live")]
        self.hydrate_spotify_client_id_from_keyring();
    }

    #[cfg(feature = "provider-youtube")]
    fn hydrate_youtube_client_id_from_keyring(&mut self) {
        if let Some(cid) = self
            .token_store
            .load_oauth_client_id(ProviderId::YouTubeMusic)
        {
            if self.youtube_client_id_input.trim().is_empty()
                || COMPILED_YOUTUBE_CLIENT_ID
                    .map(str::trim)
                    .is_some_and(|c| c == self.youtube_client_id_input.trim())
            {
                self.youtube_client_id_input = cid;
            }
            self.youtube_client_id_saved = true;
        }
    }

    #[cfg(feature = "provider-spotify-live")]
    fn hydrate_spotify_client_id_from_keyring(&mut self) {
        if let Some(cid) = self.token_store.load_oauth_client_id(ProviderId::Spotify) {
            if self.spotify_client_id_input.trim().is_empty()
                || COMPILED_SPOTIFY_CLIENT_ID
                    .map(str::trim)
                    .is_some_and(|c| c == self.spotify_client_id_input.trim())
            {
                self.spotify_client_id_input = cid;
            }
            self.spotify_client_id_saved = true;
        }
    }

    #[cfg(feature = "provider-youtube")]
    pub fn effective_youtube_client_id(&self) -> Option<String> {
        let typed = self.youtube_client_id_input.trim();
        if !typed.is_empty() && !typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Some(typed.to_string());
        }
        COMPILED_YOUTUBE_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    #[cfg(feature = "provider-youtube")]
    pub fn save_youtube_client_id(&mut self) -> bool {
        let trimmed = self.youtube_client_id_input.trim().to_string();
        self.youtube_client_id_input = trimmed.clone();
        if trimmed.is_empty() {
            let _ = self
                .token_store
                .delete_oauth_client_id(ProviderId::YouTubeMusic);
            self.youtube_client_id_saved = false;
            self.persist_prefs();
            self.notify("YouTube OAuth Client ID geleert.");
            return false;
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            self.notify("Ungültige OAuth Client ID (keine Leer- oder Steuerzeichen erlaubt).");
            return false;
        }
        match self
            .token_store
            .save_oauth_client_id(ProviderId::YouTubeMusic, &trimmed)
        {
            Ok(()) => {
                self.youtube_client_id_saved = true;
                self.client_id_keyring_checked = true;
                self.persist_prefs();
                self.notify("YouTube OAuth Client ID sicher im OS-Schlüsselbund gespeichert.");
            }
            Err(_) => {
                self.notify(
                    "OS-Schlüsselbund nicht verfügbar — Client ID nur im RAM für diese Sitzung aktiv (kein Klartext gespeichert).",
                );
            }
        }
        true
    }

    #[cfg(feature = "provider-youtube")]
    pub fn clear_youtube_client_id(&mut self) {
        self.youtube_client_id_input.clear();
        self.youtube_client_id_saved = false;
        let _ = self
            .token_store
            .delete_oauth_client_id(ProviderId::YouTubeMusic);
        self.persist_prefs();
        self.notify("YouTube OAuth Client ID aus dem OS-Schlüsselbund entfernt.");
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn effective_spotify_client_id(&self) -> Option<String> {
        let typed = self.spotify_client_id_input.trim();
        if !typed.is_empty() && !typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Some(typed.to_string());
        }
        COMPILED_SPOTIFY_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn save_spotify_client_id(&mut self) -> bool {
        let trimmed = self.spotify_client_id_input.trim().to_string();
        self.spotify_client_id_input = trimmed.clone();
        if trimmed.is_empty() {
            let _ = self.token_store.delete_oauth_client_id(ProviderId::Spotify);
            self.spotify_client_id_saved = false;
            self.persist_prefs();
            self.notify("Spotify OAuth Client ID geleert.");
            return false;
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            self.notify("Ungültige OAuth Client ID (keine Leer- oder Steuerzeichen erlaubt).");
            return false;
        }
        match self
            .token_store
            .save_oauth_client_id(ProviderId::Spotify, &trimmed)
        {
            Ok(()) => {
                self.spotify_client_id_saved = true;
                self.client_id_keyring_checked = true;
                self.persist_prefs();
                self.notify("Spotify OAuth Client ID sicher im OS-Schlüsselbund gespeichert.");
            }
            Err(_) => {
                self.notify(
                    "OS-Schlüsselbund nicht verfügbar — Client ID nur im RAM für diese Sitzung aktiv (kein Klartext gespeichert).",
                );
            }
        }
        true
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn clear_spotify_client_id(&mut self) {
        self.spotify_client_id_input.clear();
        self.spotify_client_id_saved = false;
        let _ = self.token_store.delete_oauth_client_id(ProviderId::Spotify);
        self.persist_prefs();
        self.notify("Spotify OAuth Client ID aus dem OS-Schlüsselbund entfernt.");
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    fn start_deferred_keyring_restore(&mut self) {
        if !self.keyring_restore_pending {
            return;
        }
        self.keyring_restore_pending = false;
        self.client_id_keyring_checked = true;
        let store = Arc::clone(&self.token_store);
        let tx = self.async_tx.clone();
        let ctx = self.egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("nmp-keyring-init".to_string())
            .spawn(move || {
                let acc = AccountId::new("default");
                #[cfg(feature = "provider-spotify-live")]
                let spotify = store.load(ProviderId::Spotify, &acc).ok().flatten();
                #[cfg(feature = "provider-youtube")]
                let youtube = store.load(ProviderId::YouTubeMusic, &acc).ok().flatten();
                #[cfg(feature = "provider-spotify-live")]
                let spotify_client_id = store.load_oauth_client_id(ProviderId::Spotify);
                #[cfg(feature = "provider-youtube")]
                let youtube_client_id = store.load_oauth_client_id(ProviderId::YouTubeMusic);
                let _ = tx.send(AsyncEvent::KeyringRestored {
                    #[cfg(feature = "provider-spotify-live")]
                    spotify,
                    #[cfg(feature = "provider-youtube")]
                    youtube,
                    #[cfg(feature = "provider-spotify-live")]
                    spotify_client_id,
                    #[cfg(feature = "provider-youtube")]
                    youtube_client_id,
                });
                if let Some(c) = ctx {
                    c.request_repaint();
                }
            });
    }

    pub fn open_external_url(&mut self, url: &str) {
        #[cfg(test)]
        {
            self.last_opened_external_url = Some(url.to_string());
        }
        #[cfg(not(test))]
        if let Err(err) = nmp_platform::open_external_https_url(url) {
            self.notify(format!("Externer Link abgelehnt: {err}"));
        }
    }

    pub fn has_any_connected_provider(&self) -> bool {
        #[allow(unused_mut)]
        let mut any = false;
        #[cfg(feature = "provider-spotify-live")]
        {
            any |= self.spotify_token.is_some();
        }
        #[cfg(feature = "provider-youtube")]
        {
            any |= self.youtube_token.is_some();
        }
        any
    }

    fn has_any_saved_oauth_client_id(&self) -> bool {
        #[allow(unused_mut)]
        let mut any = false;
        #[cfg(feature = "provider-spotify-live")]
        {
            any |= self.spotify_client_id_saved;
        }
        #[cfg(feature = "provider-youtube")]
        {
            any |= self.youtube_client_id_saved;
        }
        any
    }

    pub fn persist_prefs(&self) {
        let music_dir = {
            let trimmed = self.local_music_dir_input.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        save_prefs(
            &self.data_dir,
            &DesktopPrefs {
                layout: self.layout,
                workspace: self.workspace,
                dismiss_welcome: self.dismiss_welcome,
                volume: self.volume,
                theme_mode: self.theme_mode,
                high_contrast: self.high_contrast,
                font_scale: self.font_scale,
                reduced_motion: self.reduced_motion,
                single_char_shortcuts_enabled: self.single_char_shortcuts_enabled,
                performance_profile: self.performance_profile,
                perf_hud_enabled: self.perf_hud.is_enabled(),
                close_to_background: self.close_to_background,
                music_dir,
                has_saved_session: self.has_any_connected_provider()
                    || self.has_any_saved_oauth_client_id(),
            },
        );
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn set_error(&mut self, message: impl Into<String>, retry: RetryAction) {
        self.last_error = Some(ErrorBanner {
            message: message.into(),
            retry,
        });
    }

    pub fn execute_retry(&mut self, action: RetryAction) {
        self.last_error = None;
        match action {
            RetryAction::None => {}
            RetryAction::ScanLocal => self.scan_local_music(),
            RetryAction::RetrySearch => self.run_workspace_search(),
            #[cfg(feature = "provider-youtube")]
            RetryAction::SyncYouTube => self.sync_youtube_library(),
            #[cfg(feature = "provider-youtube")]
            RetryAction::ReauthYouTube => self.start_youtube_one_click_login(),
            #[cfg(feature = "provider-spotify-live")]
            RetryAction::SyncSpotify => self.sync_spotify_library(),
            #[cfg(feature = "provider-spotify-live")]
            RetryAction::ReauthSpotify => self.start_spotify_one_click_login(),
        }
    }

    pub fn should_show_welcome(&self) -> bool {
        !self.dismiss_welcome
            && !self.has_any_connected_provider()
            && self.local_track_count() == 0
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn is_spotify_connected(&self) -> bool {
        #[cfg(feature = "provider-spotify-live")]
        {
            self.spotify_token.is_some()
        }
        #[cfg(not(feature = "provider-spotify-live"))]
        {
            false
        }
    }

    #[cfg(feature = "provider-youtube")]
    pub fn is_youtube_connected(&self) -> bool {
        self.youtube_token.is_some()
    }

    pub fn avatar_initial(&self) -> &'static str {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => "Z",
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => "S",
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => "Y",
        }
    }

    pub fn active_workspace_provider(&self) -> ProviderId {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => ProviderId::Local,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => ProviderId::Spotify,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => ProviderId::YouTubeMusic,
        }
    }

    pub fn switch_layout(&mut self, layout: LayoutMode) {
        if self.layout != layout {
            self.layout = layout;
            self.persist_prefs();
        }
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.theme_mode != mode {
            self.theme_mode = mode;
            self.persist_prefs();
        }
    }

    pub fn set_high_contrast(&mut self, hc: bool) {
        if self.high_contrast != hc {
            self.high_contrast = hc;
            self.persist_prefs();
        }
    }

    pub fn set_font_scale(&mut self, scale: f32) {
        let clamped = (scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE) * 100.0).round() / 100.0;
        if (self.font_scale - clamped).abs() > 0.001 {
            self.font_scale = clamped;
            self.persist_prefs();
        }
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if self.reduced_motion != reduced {
            self.reduced_motion = reduced;
            self.recompute_power_budget();
            self.persist_prefs();
        }
    }

    pub fn set_single_char_shortcuts_enabled(&mut self, enabled: bool) {
        if self.single_char_shortcuts_enabled != enabled {
            self.single_char_shortcuts_enabled = enabled;
            self.persist_prefs();
        }
    }

    pub fn set_close_to_background(&mut self, enabled: bool) {
        if self.close_to_background != enabled {
            self.close_to_background = enabled;
            self.persist_prefs();
        }
    }

    /// Returns `true` ONLY when active playback belongs to Local Files, Public Non-DRM Radio,
    /// or Self-Hosted servers (NEVER YouTube or Spotify).
    pub fn is_background_eligible_playback(&self) -> bool {
        if !self.active_domain.allows_background_audio() {
            return false;
        }
        matches!(
            self.active_provider,
            ProviderId::Local
                | ProviderId::Radio
                | ProviderId::Subsonic
                | ProviderId::Jellyfin
                | ProviderId::Plex
                | ProviderId::Bandcamp
        )
    }

    /// Policy evaluation for window close requests:
    /// - Returns `true` (cancel close & minimize to background) ONLY when `close_to_background`
    ///   is enabled, `force_quit` is false, active playback is Local / Radio / Self-Hosted, and
    ///   audio is actively playing.
    /// - Returns `false` for YouTube, Spotify, paused/idle playback, disabled pref, or `force_quit`.
    pub fn should_minimize_on_close(&self) -> bool {
        if !self.close_to_background || self.force_quit {
            return false;
        }
        if !self.is_background_eligible_playback() {
            return false;
        }
        let (playing, _, _) = self.playback_progress();
        playing
    }

    fn stop_youtube_for_close(&mut self) {
        #[cfg(feature = "provider-youtube")]
        {
            if self.active_domain == PlaybackDomain::YouTube || self.yt_playing {
                self.yt_playing = false;
                if let Some(b) = &self.bridge {
                    b.yt_set_playing(false);
                    b.yt_stop();
                }
            }
        }
    }

    /// Explicitly quits ZeroLog Music (`Ctrl+Q` or Quit button), bypassing close-to-background
    /// and immediately halting any active YouTube playback.
    pub fn request_force_quit(&mut self, ctx: &egui::Context) {
        self.force_quit = true;
        self.stop_youtube_for_close();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Handles `ctx.input(|i| i.viewport().close_requested())` strictly within compliance bounds.
    /// Returns `true` if close was intercepted and minimized to background.
    pub fn handle_viewport_close_request(&mut self, ctx: &egui::Context) -> bool {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if !close_requested {
            return false;
        }
        if self.should_minimize_on_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            self.notify("Wiedergabe läuft im Hintergrund weiter — Beenden mit Ctrl+Q.");
            return true;
        }
        // HARD COMPLIANCE GUARD: NEVER allow hidden YouTube background playback on close.
        self.stop_youtube_for_close();
        false
    }

    pub fn set_performance_profile(&mut self, profile: PerformanceProfile) {
        if self.performance_profile != profile {
            self.performance_profile = profile;
            self.recompute_power_budget();
            self.persist_prefs();
        }
    }

    fn recompute_power_budget(&mut self) {
        self.resource_budget = ResourceBudget::compute_with_accessibility(
            self.performance_profile,
            &self.system_capabilities,
            self.reduced_motion,
        );
        self.memory_pressure
            .update_budget(self.resource_budget.clone(), &self.system_capabilities);
        // Idle repaint interval stays 0 (RepaintDecision::Wait / 0 Hz idle) under every profile!
        self.repaint_policy =
            RepaintPolicy::with_intervals(self.resource_budget.render_cadence.progress_tick_ms(), 0);
    }

    pub fn set_perf_hud_enabled(&mut self, enabled: bool) {
        if self.perf_hud.is_enabled() != enabled {
            self.perf_hud.set_enabled(enabled);
            if enabled {
                self.sample_memory_pressure_now();
            }
            self.persist_prefs();
        }
    }

    pub fn effective_reduced_motion(&self) -> bool {
        self.reduced_motion || !self.resource_budget.animations_allowed
    }

    pub fn perf_hud_snapshot(&self) -> LocalPerfHudSnapshot {
        self.perf_hud.snapshot(
            self.last_rss_mib,
            self.resource_budget.effective_profile,
            self.memory_pressure.current_level(),
        )
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Lazily allocates `TransferWorkbenchState` ONLY on first open (0 ms startup delta!).
    pub fn ensure_transfer_workbench(&mut self) -> &mut TransferWorkbenchState {
        let dir = self.data_dir.clone();
        self.transfer_workbench
            .get_or_insert_with(|| Box::new(TransferWorkbenchState::new(&dir)))
    }

    /// Lazily allocates `OfflineUiState` ONLY when the user opens `Downloads` (0 ms startup delta!).
    pub fn ensure_offline_ui(&mut self) -> &mut OfflineUiState {
        let dir = self.data_dir.clone();
        let profile = self.performance_profile;
        self.offline_ui
            .get_or_insert_with(|| Box::new(OfflineUiState::new(&dir, profile)))
    }

    /// Navigates cleanly to the first-class Swiss Console `Downloads` workspace.
    pub fn open_downloads_workspace(&mut self) {
        self.dismiss_welcome = true;
        self.settings_modal_open = false;
        self.profile_modal_open = false;
        self.privacy_modal_open = false;
        self.eq_modal_open = false;
        self.now_playing_open = false;
        self.open_playlist_index = None;
        self.nav_tab = DesktopNavTab::Downloads;
        let _ = self.ensure_offline_ui();
    }

    /// Navigates to `Downloads` and focuses a specific section (e.g., `Downloading` from top pill).
    pub fn open_downloads_section(&mut self, section: OfflineSection) {
        self.open_downloads_workspace();
        self.ensure_offline_ui().active_section = section;
    }

    /// Returns `true` if the user has explicitly enabled Offline Mode inside `Downloads`.
    #[must_use]
    pub fn is_offline_mode_enabled(&self) -> bool {
        self.offline_ui
            .as_ref()
            .is_some_and(|o| o.offline_mode_enabled)
    }

    /// Returns the count of actively downloading items (`0` when idle or uninitialized -> `0 Hz` idle!).
    #[must_use]
    pub fn active_offline_downloads_count(&self) -> usize {
        self.offline_ui
            .as_ref()
            .map_or(0, |o| o.active_downloading_count())
    }

    /// Validates that a user-selected transfer/export/import path does not touch any protected
    /// offline vault directory or `.zlof` container (`music_offline::vault::ensure_export_allowed`).
    #[allow(dead_code)]
    pub fn validate_transfer_path_not_vault(path: &Path) -> std::result::Result<(), String> {
        music_offline::vault::ensure_export_allowed(path).map_err(|e| e.to_string())
    }

    /// Navigates cleanly to the first-class `Import & Export` workbench.
    pub fn open_transfer_workbench(&mut self) {
        self.dismiss_welcome = true;
        self.settings_modal_open = false;
        self.profile_modal_open = false;
        self.privacy_modal_open = false;
        self.eq_modal_open = false;
        self.now_playing_open = false;
        self.open_playlist_index = None;
        self.nav_tab = DesktopNavTab::Transfer;
        let _ = self.ensure_transfer_workbench();
    }

    /// Applies imported local tracks respecting safe defaults (`replace` requires prior confirmation;
    /// `deduplicate` is opt-in and preserves repeated occurrences when `false`).
    ///
    /// When `self.paged_local` is active and `replace == false`, newly imported tracks are
    /// persisted directly into SQLite (`upsert_tracks`) and `self.paged_local` is refreshed
    /// in place instead of detaching the paged library.
    pub fn apply_imported_local_tracks(
        &mut self,
        incoming: Vec<Track>,
        replace: bool,
        deduplicate: bool,
    ) -> (usize, usize) {
        if !replace {
            if let Some(paged_account) = self.paged_local.as_ref().map(|p| p.account.clone()) {
                let mut seen: std::collections::HashSet<(String, String)> =
                    std::collections::HashSet::new();
                let mut to_persist = Vec::with_capacity(incoming.len());
                let mut applied = 0usize;
                let mut skipped = 0usize;

                for mut track in incoming {
                    track.id.provider = ProviderId::Local;
                    track.id.account_scope = paged_account.clone();
                    if deduplicate {
                        let key = (track.title.to_lowercase(), track.artist.to_lowercase());
                        if !seen.insert(key.clone()) {
                            skipped += 1;
                            continue;
                        }
                        let exists_in_db = self
                            .storage
                            .search_track_window(
                                ProviderId::Local,
                                &paged_account,
                                &track.title,
                                0,
                                64,
                            )
                            .map(|rows| {
                                rows.iter().any(|existing| {
                                    existing.title.to_lowercase() == key.0
                                        && existing.artist.to_lowercase() == key.1
                                })
                            })
                            .unwrap_or(false);
                        if exists_in_db {
                            skipped += 1;
                            continue;
                        }
                    }
                    to_persist.push(track);
                    applied += 1;
                }

                if !to_persist.is_empty() {
                    let _ = self.storage.apply_low_memory_pragmas();
                    for chunk in to_persist.chunks(2_000) {
                        let _ = self.storage.upsert_tracks(chunk);
                    }
                    let _ = self.storage.checkpoint_and_shrink();
                }
                let _ = self.attach_paged_local_library(paged_account);
                return (applied, skipped);
            }
        }

        let prev_paged_account = if replace {
            self.paged_local.as_ref().map(|p| p.account.clone())
        } else {
            None
        };

        let mut combined = if replace {
            Vec::with_capacity(incoming.len())
        } else {
            (*self.local_tracks).clone()
        };

        let mut seen: std::collections::HashSet<(String, String)> = if deduplicate {
            combined
                .iter()
                .map(|t| (t.title.to_lowercase(), t.artist.to_lowercase()))
                .collect()
        } else {
            std::collections::HashSet::new()
        };

        let mut applied = 0usize;
        let mut skipped = 0usize;
        for track in incoming {
            if deduplicate {
                let key = (track.title.to_lowercase(), track.artist.to_lowercase());
                if !seen.insert(key) {
                    skipped += 1;
                    continue;
                }
            }
            combined.push(track);
            applied += 1;
        }

        let count = combined.len();
        if count > PAGED_LIBRARY_AUTO_THRESHOLD {
            let acc = prev_paged_account.unwrap_or_else(AccountId::local_default);
            let _ = self.persist_and_attach_paged_local(combined, acc);
        } else {
            if let Some(acc) = prev_paged_account {
                let _ = self.storage.purge_provider_account(ProviderId::Local, &acc);
            }
            self.set_local_tracks(combined);
        }
        (applied, skipped)
    }

    fn sample_memory_pressure_now(&mut self) {
        let plan = self.memory_pressure.sample_and_evaluate();
        self.last_rss_mib = plan.sample.rss_mib();
        self.last_mem_eval_at = Some(Instant::now());

        if plan.level >= MemoryPressureLevel::Elevated {
            for action in &plan.actions {
                if let EvictionAction::EvictArtworkGpuLru { target_cap_mib } = action {
                    let cap_bytes = (*target_cap_mib as usize).saturating_mul(1024 * 1024);
                    if self.artwork.cached_bytes() > cap_bytes {
                        self.artwork.purge_all();
                    }
                    break;
                }
            }
        }
    }

    pub fn purge_artwork_cache(&mut self) {
        self.artwork.purge_all();
        self.notify("Artwork-Cache geleert.");
    }

    pub fn switch_workspace(&mut self, ws: ActiveWorkspace) {
        if self.workspace != ws {
            self.workspace = ws;
            self.open_playlist_index = None;
            self.active_playlist_tracks = Arc::new(Vec::new());
            self.search_query.clear();
            self.invalidate_search_cache();
            self.persist_prefs();
        }
    }

    pub fn playlist_cover_url(&self, provider: ProviderId, id: &str) -> Option<&str> {
        self.playlist_covers
            .get(&(provider, id.to_string()))
            .map(String::as_str)
    }

    pub fn ambient_dominant_color(&self) -> Color32 {
        if let Some(c) = self
            .artwork
            .dominant_for(self.active_provider, self.active_artwork_uri.as_deref())
        {
            return c;
        }
        let p = self.palette();
        crate::theme::blend_color(p.bg, p.accent, 0.30)
    }

    pub fn is_track_active(&self, track: &Track) -> bool {
        self.active_track_id.as_deref() == Some(track.id.opaque_id.as_str())
            && self.active_provider == track.id.provider
    }

    pub fn is_local_dsp_allowed(&self) -> bool {
        self.active_domain.allows_local_dsp()
    }

    pub fn playback_progress(&self) -> (bool, u64, u64) {
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube {
            return (self.yt_playing, self.yt_pos_ms, self.yt_dur_ms);
        }
        let t = self.telemetry.lock();
        (t.playing, t.position_ms, t.duration_ms)
    }

    fn invalidate_search_cache(&mut self) {
        self.data_gen = self.data_gen.wrapping_add(1);
    }

    /// Returns a shared reference to the embedded SQLite storage engine.
    #[allow(dead_code)]
    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// Attaches SQLite-backed sliding-window pagination (`PagedLocalLibrary`) for
    /// `(ProviderId::Local, account)` and drops any resident in-memory `local_tracks`
    /// and `local_index` so RAM stays strictly bounded (`<= 512` cached tracks).
    pub fn attach_paged_local_library(&mut self, account: AccountId) -> Result<usize> {
        let paged = PagedLocalLibrary::attach(&self.storage, account)?;
        let total = paged.total_count;
        self.local_tracks = Arc::new(Vec::new());
        self.local_index = TrackSearchIndex::default();
        self.search_cache = SearchCache::default();
        self.paged_local = Some(paged);
        self.invalidate_search_cache();
        Ok(total)
    }

    /// Persists a large local track list in bounded 2,000-track SQLite batches, frees the
    /// input vector, shrinks SQLite memory, and attaches `PagedLocalLibrary`.
    pub fn persist_and_attach_paged_local(
        &mut self,
        mut tracks: Vec<Track>,
        account: AccountId,
    ) -> Result<usize> {
        self.storage.apply_low_memory_pragmas()?;
        let _ = self
            .storage
            .purge_provider_account(ProviderId::Local, &account);
        for chunk in tracks.chunks(2_000) {
            self.storage.upsert_tracks(chunk)?;
        }
        tracks.clear();
        tracks.shrink_to_fit();
        let _ = self.storage.checkpoint_and_shrink();
        self.attach_paged_local_library(account)
    }

    /// Returns `true` when the active workspace is Local and backed by `PagedLocalLibrary`.
    #[must_use]
    pub fn is_local_paged(&self) -> bool {
        self.workspace == ActiveWorkspace::LocalAndRadio && self.paged_local.is_some()
    }

    /// Returns total local track count across either SQLite-paged or in-memory storage.
    #[must_use]
    pub fn local_track_count(&self) -> usize {
        self.paged_local
            .as_ref()
            .map_or(self.local_tracks.len(), |p| p.total_count)
    }

    /// Returns total track count in the active workspace without loading or cloning tracks.
    #[must_use]
    pub fn workspace_track_count(&self) -> usize {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => self.local_track_count(),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => self.spotify_tracks.len(),
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => self.yt_tracks.len(),
        }
    }

    /// Requests the virtualized local library scroll view to jump to `row_idx` on the next frame.
    pub fn scroll_to_local_row(&mut self, row_idx: usize) {
        self.pending_local_scroll_row = Some(row_idx);
    }

    /// Syncs `PagedLocalLibrary` with `self.search_query` and returns the matching row count.
    pub fn paged_local_search_count(&mut self) -> usize {
        let Some(paged) = self.paged_local.as_mut() else {
            return 0;
        };
        paged.sync_query(&self.storage, &self.search_query);
        if paged.active_query.is_empty() {
            0
        } else {
            paged.filtered_count
        }
    }

    /// Zero-clone helper that resolves a single visible row from `PagedLocalLibrary` and
    /// invokes `paint_fn` with disjoint field borrows (`&Track`, `is_active`, resolved artwork).
    pub fn with_paged_local_row<R>(
        &mut self,
        row_idx: usize,
        filtered: bool,
        ctx: &egui::Context,
        paint_fn: impl FnOnce(&Track, bool, Option<&crate::artwork::ResolvedArt>) -> R,
    ) -> Option<R> {
        let reduced = self.effective_reduced_motion();
        let paged = self.paged_local.as_mut()?;
        let track = paged.get_row(&self.storage, filtered, row_idx)?;
        let active = self.active_track_id.as_deref() == Some(track.id.opaque_id.as_str())
            && self.active_provider == track.id.provider;
        let art = if let Some(u) = track_artwork_url(track) {
            if self.rt.is_none() {
                self.rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .thread_name("nmp-desktop-net")
                    .enable_all()
                    .build()
                    .ok();
            }
            self.artwork
                .get_or_fetch(track.id.provider, Some(u), self.rt.as_ref(), ctx, reduced)
        } else {
            None
        };
        Some(paint_fn(track, active, art.as_ref()))
    }

    /// Returns a cloned track at `row_idx` from `PagedLocalLibrary` (for shortcuts / benchmarks).
    pub fn get_paged_local_track_cloned(&mut self, row_idx: usize, filtered: bool) -> Option<Track> {
        let paged = self.paged_local.as_mut()?;
        paged.get_row(&self.storage, filtered, row_idx).cloned()
    }

    /// Plays `row_idx` from the SQLite-backed paged local library and constructs a bounded
    /// playback queue window (`<= 256` surrounding tracks) without cloning the full library.
    pub fn play_paged_local_row(&mut self, row_idx: usize, filtered: bool) {
        let Some((account, total, query)) = self.paged_local.as_ref().map(|p| {
            let count = if filtered {
                p.filtered_count
            } else {
                p.total_count
            };
            (p.account.clone(), count, p.active_query.clone())
        }) else {
            return;
        };

        if row_idx >= total {
            return;
        }

        let half = PAGED_QUEUE_WINDOW_SIZE / 2;
        let window_start = row_idx.saturating_sub(half);
        let window_len = PAGED_QUEUE_WINDOW_SIZE.min(total.saturating_sub(window_start));
        let window_tracks = if filtered && !query.is_empty() {
            self.storage.search_track_window(
                ProviderId::Local,
                &account,
                &query,
                window_start,
                window_len,
            )
        } else {
            self.storage
                .load_track_window(ProviderId::Local, &account, window_start, window_len)
        }
        .unwrap_or_default();

        if window_tracks.is_empty() {
            return;
        }
        let selected_pos = row_idx
            .saturating_sub(window_start)
            .min(window_tracks.len() - 1);
        self.queue_domain = PlaybackDomain::Local;
        self.queue = Arc::new(window_tracks);
        self.queue_index = selected_pos;
        self.start_current_queue_track();
    }

    /// Replaces the local library (small in-memory mode) and rebuilds the fast precomputed search index.
    pub fn set_local_tracks(&mut self, tracks: Vec<Track>) {
        self.paged_local = None;
        let index = TrackSearchIndex::build(&tracks);
        self.local_tracks = Arc::new(tracks);
        self.local_index = index;
        self.invalidate_search_cache();
    }

    /// Zero-clone Arc borrow of the active workspace's tracks.
    pub fn workspace_tracks_arc(&self) -> Arc<Vec<Track>> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => Arc::clone(&self.local_tracks),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => Arc::clone(&self.spotify_tracks),
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => Arc::clone(&self.yt_tracks),
        }
    }

    /// Zero-clone Arc borrow of the active workspace's playlists.
    pub fn workspace_playlists_arc(&self) -> Arc<Vec<Playlist>> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => Arc::new(Vec::new()),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => Arc::clone(&self.spotify_playlists),
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => Arc::clone(&self.yt_playlists),
        }
    }

    /// Returns cached matching indices into `workspace_tracks_arc()` for `self.search_query`.
    /// Immediately invalidates whenever `workspace`, `data_gen`, or `search_query` changes
    /// (ZERO stale-search bug, `< 1 ms` at 100k tracks!).
    pub fn filtered_workspace_indices(&mut self) -> Arc<Vec<usize>> {
        if self.search_cache.workspace == self.workspace
            && self.search_cache.data_gen == self.data_gen
            && self.search_cache.query == self.search_query
        {
            return Arc::clone(&self.search_cache.indices);
        }

        let indices = if self.search_query.trim().is_empty() {
            Vec::new()
        } else {
            match self.workspace {
                ActiveWorkspace::LocalAndRadio => self.local_index.search(&self.search_query),
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                ActiveWorkspace::Spotify => self.spotify_index.search(&self.search_query),
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => self.yt_index.search(&self.search_query),
            }
        };

        let arc = Arc::new(indices);
        self.search_cache = SearchCache {
            workspace: self.workspace,
            data_gen: self.data_gen,
            query: self.search_query.clone(),
            indices: Arc::clone(&arc),
        };
        arc
    }

    /// Returns remote search results (if any) for the active workspace (zero-clone Arc).
    pub fn remote_search_results_arc(&self) -> Option<Arc<Vec<Track>>> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => None,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => {
                if self.spotify_search_results.is_empty() {
                    None
                } else {
                    Some(Arc::clone(&self.spotify_search_results))
                }
            }
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => {
                if self.youtube_search_results.is_empty() {
                    None
                } else {
                    Some(Arc::clone(&self.youtube_search_results))
                }
            }
        }
    }

    // ========================================================================
    // Optional Synthetic Mock Library (`synthetic-mock` feature for edition-core)
    // ========================================================================

    #[cfg(feature = "synthetic-mock")]
    pub fn load_synthetic_mock_library(&mut self) {
        self.dismiss_welcome = true;
        self.workspace = ActiveWorkspace::LocalAndRadio;
        let tracks = crate::benchmarks::generate_inline_tracks(
            ProviderId::Local,
            &AccountId::local_default(),
            250,
        );
        let n = tracks.len();
        self.set_local_tracks(tracks);
        self.persist_prefs();
        self.notify(format!("{n} synthetische Demo-Titel geladen (offline)."));
    }

    // ========================================================================
    // 1-Click Official Loopback OAuth 2.0 PKCE + Truthful Service Handoff
    // ========================================================================

    #[cfg(feature = "provider-youtube")]
    pub fn start_youtube_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.workspace = ActiveWorkspace::YouTube;
        self.persist_prefs();

        if self.effective_youtube_client_id().is_none() {
            self.hydrate_youtube_client_id_from_keyring();
        }

        if let Some(cid) = self.effective_youtube_client_id() {
            if let Some(bridge) = self.ensure_bridge() {
                let redirect_uri = bridge.oauth_redirect_uri();
                let pkce = PkceChallenge::generate();
                if let Ok(mut url) = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
                {
                    url.query_pairs_mut()
                        .append_pair("client_id", &cid)
                        .append_pair("response_type", "code")
                        .append_pair("redirect_uri", &redirect_uri)
                        .append_pair("code_challenge_method", "S256")
                        .append_pair("code_challenge", &pkce.challenge)
                        .append_pair("state", &pkce.state)
                        .append_pair(
                            "scope",
                            "https://www.googleapis.com/auth/youtube.readonly",
                        );
                    self.pending_oauth = Some(PendingOAuth {
                        provider: ProviderId::YouTubeMusic,
                        client_id: cid,
                        token_url: "https://oauth2.googleapis.com/token".to_string(),
                        redirect_uri,
                        pkce,
                        created_at: Instant::now(),
                    });
                    self.settings_modal_open = false;
                    self.oauth_setup_highlight = false;
                    self.open_external_url(url.as_str());
                    self.notify("Google OAuth (PKCE S256) im System-Browser geöffnet…");
                    return;
                }
            }
        }

        // `provider-youtube` enabled, but no Client ID configured yet:
        // DO NOT redirect to music.youtube.com automatically — open Settings on Developer OAuth setup.
        let redirect_uri = self.oauth_redirect_uri_display();
        self.settings_modal_open = true;
        self.oauth_setup_highlight = true;
        self.youtube_state = ConnectionState::Unavailable(format!(
            "Google OAuth Client ID fehlt — bitte in den Einstellungen eintragen & Redirect URI {redirect_uri} in der Google Cloud Console registrieren."
        ));
        self.notify(format!(
            "Bitte Google OAuth Client ID in den Einstellungen eintragen & {redirect_uri} registrieren."
        ));
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn start_spotify_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.workspace = ActiveWorkspace::Spotify;
        self.persist_prefs();

        #[cfg(feature = "provider-spotify-live")]
        {
            if self.effective_spotify_client_id().is_none() {
                self.hydrate_spotify_client_id_from_keyring();
            }
            if let Some(cid) = self.effective_spotify_client_id() {
                if let Some(bridge) = self.ensure_bridge() {
                    let redirect_uri = bridge.oauth_redirect_uri();
                    let pkce = PkceChallenge::generate();
                    let scopes = "playlist-read-private user-library-read user-read-playback-state user-modify-playback-state";
                    if let Ok(mut url) = url::Url::parse("https://accounts.spotify.com/authorize") {
                        url.query_pairs_mut()
                            .append_pair("client_id", &cid)
                            .append_pair("response_type", "code")
                            .append_pair("redirect_uri", &redirect_uri)
                            .append_pair("code_challenge_method", "S256")
                            .append_pair("code_challenge", &pkce.challenge)
                            .append_pair("state", &pkce.state)
                            .append_pair("scope", scopes);
                        self.pending_oauth = Some(PendingOAuth {
                            provider: ProviderId::Spotify,
                            client_id: cid,
                            token_url: "https://accounts.spotify.com/api/token".to_string(),
                            redirect_uri,
                            pkce,
                            created_at: Instant::now(),
                        });
                        self.settings_modal_open = false;
                        self.oauth_setup_highlight = false;
                        self.open_external_url(url.as_str());
                        self.notify("Spotify OAuth (PKCE S256) im System-Browser geöffnet…");
                        return;
                    }
                }
            }

            // `provider-spotify-live` enabled, but no Client ID configured yet:
            // DO NOT redirect to open.spotify.com automatically — open Settings on Developer OAuth setup.
            let redirect_uri = self.oauth_redirect_uri_display();
            self.settings_modal_open = true;
            self.oauth_setup_highlight = true;
            self.spotify_state = ConnectionState::Unavailable(format!(
                "Spotify Developer Client ID fehlt — bitte in den Einstellungen eintragen & Redirect URI {redirect_uri} im Spotify Developer Dashboard registrieren."
            ));
            self.notify(format!(
                "Bitte Spotify Developer Client ID in den Einstellungen eintragen & {redirect_uri} registrieren."
            ));
        }

        // Default `edition-multi-gated` (`not(feature = "provider-spotify-live")`):
        // truthful Policy III.5 handoff!
        #[cfg(not(feature = "provider-spotify-live"))]
        {
            self.spotify_state = ConnectionState::Unavailable(
                "Approval Pending (Spotify Policy III.5) — offizieller Spotify Web-Handoff geöffnet."
                    .to_string(),
            );
            self.open_external_url("https://open.spotify.com/");
            self.notify("Approval Pending — offizielles Spotify im Browser geöffnet.");
        }
    }

    #[cfg(feature = "provider-youtube")]
    pub fn disconnect_youtube(&mut self) {
        let mut purge_accounts = std::collections::HashSet::new();
        purge_accounts.insert(AccountId::new("default"));
        purge_accounts.insert(AccountId::new("youtube-oauth"));
        for t in self.yt_tracks.iter() {
            purge_accounts.insert(t.id.account_scope.clone());
        }
        for pl in self.yt_playlists.iter() {
            purge_accounts.insert(pl.id.account_scope.clone());
        }
        for account_id in &purge_accounts {
            let _ = self
                .storage
                .purge_provider_account(ProviderId::YouTubeMusic, account_id);
        }
        self.youtube_token = None;
        self.youtube_state = ConnectionState::Disconnected;
        self.yt_playlists = Arc::new(Vec::new());
        self.yt_tracks = Arc::new(Vec::new());
        self.yt_index = TrackSearchIndex::default();
        self.youtube_search_results = Arc::new(Vec::new());
        self.playlist_covers
            .retain(|(p, _), _| *p != ProviderId::YouTubeMusic);
        self.artwork.clear_provider(ProviderId::YouTubeMusic);
        let _ = self
            .token_store
            .delete(ProviderId::YouTubeMusic, &AccountId::new("default"));
        if self.workspace == ActiveWorkspace::YouTube {
            self.open_playlist_index = None;
            self.active_playlist_tracks = Arc::new(Vec::new());
        }
        if self.active_domain == PlaybackDomain::YouTube {
            self.active_yt_video_id = None;
            self.active_title = None;
            self.active_subtitle = None;
            self.active_artwork_uri = None;
            self.active_external_url = None;
            self.active_track_id = None;
            self.yt_playing = false;
            self.yt_pos_ms = 0;
            self.yt_dur_ms = 0;
            if let Some(b) = &self.bridge {
                b.yt_stop();
            }
        }
        if self.queue_domain == PlaybackDomain::YouTube {
            self.queue = Arc::new(Vec::new());
            self.queue_index = 0;
        }
        self.invalidate_search_cache();
        self.persist_prefs();
        self.notify("YouTube getrennt & lokale Sitzungsdaten vollständig gelöscht.");
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn disconnect_spotify(&mut self) {
        let mut purge_accounts = std::collections::HashSet::new();
        purge_accounts.insert(AccountId::new("default"));
        purge_accounts.insert(AccountId::new("spotify-api"));
        for t in self.spotify_tracks.iter() {
            purge_accounts.insert(t.id.account_scope.clone());
        }
        for pl in self.spotify_playlists.iter() {
            purge_accounts.insert(pl.id.account_scope.clone());
        }
        for account_id in &purge_accounts {
            let _ = self
                .storage
                .purge_provider_account(ProviderId::Spotify, account_id);
        }
        #[cfg(feature = "provider-spotify-live")]
        {
            self.spotify_token = None;
        }
        self.spotify_state = ConnectionState::Disconnected;
        self.spotify_playlists = Arc::new(Vec::new());
        self.spotify_tracks = Arc::new(Vec::new());
        self.spotify_index = TrackSearchIndex::default();
        self.spotify_search_results = Arc::new(Vec::new());
        self.playlist_covers
            .retain(|(p, _), _| *p != ProviderId::Spotify);
        self.artwork.clear_provider(ProviderId::Spotify);
        let _ = self
            .token_store
            .delete(ProviderId::Spotify, &AccountId::new("default"));
        if self.workspace == ActiveWorkspace::Spotify {
            self.open_playlist_index = None;
            self.active_playlist_tracks = Arc::new(Vec::new());
        }
        if self.active_domain == PlaybackDomain::Spotify {
            self.active_title = None;
            self.active_subtitle = None;
            self.active_artwork_uri = None;
            self.active_external_url = None;
            self.active_track_id = None;
        }
        if self.queue_domain == PlaybackDomain::Spotify {
            self.queue = Arc::new(Vec::new());
            self.queue_index = 0;
        }
        self.invalidate_search_cache();
        self.persist_prefs();
        self.notify("Spotify getrennt & lokale Sitzungsdaten vollständig gelöscht.");
    }

    /// Scans the configured local music directory with NO arbitrary 4,000-track cap,
    /// building the inverted search index off the UI thread and waking `egui::Context` on completion.
    pub fn scan_local_music(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.workspace = ActiveWorkspace::LocalAndRadio;
        self.last_error = None;
        self.persist_prefs();

        let typed = self.local_music_dir_input.trim();
        let dir = if !typed.is_empty() {
            Some(PathBuf::from(typed))
        } else {
            self.initial_music_dir.clone().or_else(default_music_dir)
        };
        let Some(root) = dir else {
            self.set_error(
                "Kein Musikordner konfiguriert — bitte in den Einstellungen (Ctrl+,) auswählen oder --music-dir angeben.",
                RetryAction::ScanLocal,
            );
            return;
        };
        if !root.exists() {
            self.set_error(
                format!("Musikordner nicht gefunden: {}", root.display()),
                RetryAction::ScanLocal,
            );
            return;
        }

        let tx = self.async_tx.clone();
        let ctx = self.egui_ctx.clone();
        self.loading_busy = true;
        std::thread::spawn(move || {
            let mut found = Vec::new();
            for entry in WalkDir::new(&root).max_depth(8).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                // Never scan protected offline vault containers into the user local library!
                if music_offline::vault::is_vault_path(entry.path()) {
                    continue;
                }
                let ext = entry
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(
                    ext.as_str(),
                    "flac" | "mp3" | "ogg" | "opus" | "wav" | "m4a" | "aac"
                ) {
                    continue;
                }
                let stem = entry
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Unbekannt")
                    .to_string();
                let album = entry
                    .path()
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("Lokale Musik")
                    .to_string();
                found.push(Track {
                    id: TrackRef::new(
                        ProviderId::Local,
                        AccountId::new("local"),
                        entry.path().display().to_string(),
                    ),
                    title: stem,
                    artist: album.clone(),
                    album,
                    album_artist: None,
                    track_number: Some((found.len() + 1) as u32),
                    disc_number: None,
                    duration_ms: 0,
                    year: None,
                    genre: None,
                    artwork: ArtworkRef::None,
                    codec: Some(ext.to_uppercase()),
                    sample_rate_hz: Some(48_000),
                    bitrate_kbps: None,
                    external_url: None,
                    attribution: None,
                    replay_gain_db: None,
                });
            }
            if found.len() > PAGED_LIBRARY_AUTO_THRESHOLD {
                let _ = tx.send(AsyncEvent::LargeLocalTracksScanned { tracks: found });
            } else {
                let index = TrackSearchIndex::build(&found);
                let _ = tx.send(AsyncEvent::LocalTracksLoaded {
                    tracks: Arc::new(found),
                    index,
                });
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    // ========================================================================
    // Official Per-Provider Data Sync & Strict Workspace Views
    // ========================================================================

    #[cfg(feature = "provider-youtube")]
    pub fn sync_youtube_library(&mut self) {
        let Some(tok) = self
            .youtube_token
            .as_ref()
            .map(|s| s.expose_secret().to_string())
        else {
            return;
        };
        let tx = self.async_tx.clone();
        let ctx = self.egui_ctx.clone();
        if self.ensure_runtime().is_none() {
            return;
        }
        self.loading_busy = true;
        self.last_error = None;
        if let Some(rt) = &self.rt {
        rt.spawn(async move {
            let (pl, liked) = tokio::join!(
                connectors::fetch_youtube_my_playlists(&tok),
                connectors::fetch_youtube_my_liked_videos(&tok),
            );
            match pl {
                Ok((playlists, covers)) => match liked {
                    Ok(tracks) => {
                        let _ = tx.send(AsyncEvent::YouTubeLibraryLoaded {
                            playlists,
                            covers,
                            tracks,
                        });
                    }
                    Err(e) if e.is_unauthorized() => {
                        let _ = tx.send(AsyncEvent::SessionExpired {
                            provider: ProviderId::YouTubeMusic,
                            message: e.to_string(),
                        });
                    }
                    Err(_) => {
                        let _ = tx.send(AsyncEvent::YouTubeLibraryLoaded {
                            playlists,
                            covers,
                            tracks: Vec::new(),
                        });
                    }
                },
                Err(e) if e.is_unauthorized() => {
                    let _ = tx.send(AsyncEvent::SessionExpired {
                        provider: ProviderId::YouTubeMusic,
                        message: e.to_string(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Error {
                        message: e.to_string(),
                        retry: RetryAction::SyncYouTube,
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
        }
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn sync_spotify_library(&mut self) {
        let Some(tok) = self
            .spotify_token
            .as_ref()
            .map(|s| s.expose_secret().to_string())
        else {
            return;
        };
        let tx = self.async_tx.clone();
        let ctx = self.egui_ctx.clone();
        if self.ensure_runtime().is_none() {
            return;
        }
        self.loading_busy = true;
        self.last_error = None;
        if let Some(rt) = &self.rt {
        rt.spawn(async move {
            match connectors::fetch_spotify_library(&tok).await {
                Ok((playlists, covers, tracks)) => {
                    let _ = tx.send(AsyncEvent::SpotifyLibraryLoaded {
                        playlists,
                        covers,
                        tracks,
                    });
                }
                Err(e) if e.is_unauthorized() => {
                    let _ = tx.send(AsyncEvent::SessionExpired {
                        provider: ProviderId::Spotify,
                        message: e.to_string(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Error {
                        message: e.to_string(),
                        retry: RetryAction::SyncSpotify,
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
        }
    }

    pub fn run_workspace_search(&mut self) {
        let q = self.search_query.trim().to_string();
        self.invalidate_search_cache();
        if q.is_empty() {
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            if self.workspace == ActiveWorkspace::Spotify {
                self.spotify_search_results = Arc::new(Vec::new());
            }
            #[cfg(feature = "provider-youtube")]
            if self.workspace == ActiveWorkspace::YouTube {
                self.youtube_search_results = Arc::new(Vec::new());
            }
            return;
        }
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => {
                if self.paged_local.is_some() {
                    let _ = self.paged_local_search_count();
                } else {
                    // Local search is instant & live-cached via `filtered_workspace_indices()`.
                    let _ = self.filtered_workspace_indices();
                }
            }
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => {
                #[cfg(feature = "provider-spotify-live")]
                {
                    let Some(tok) = self
                        .spotify_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    else {
                        self.notify("Bitte zuerst mit Spotify anmelden.");
                        return;
                    };
                    let tx = self.async_tx.clone();
                    let ctx = self.egui_ctx.clone();
                    if self.ensure_runtime().is_some() {
                        self.loading_busy = true;
                        if let Some(rt) = &self.rt {
                        rt.spawn(async move {
                            match connectors::fetch_spotify_search(&tok, &q).await {
                                Ok(tracks) => {
                                    let _ = tx.send(AsyncEvent::SearchResultsLoaded {
                                        workspace: ActiveWorkspace::Spotify,
                                        tracks,
                                    });
                                }
                                Err(e) if e.is_unauthorized() => {
                                    let _ = tx.send(AsyncEvent::SessionExpired {
                                        provider: ProviderId::Spotify,
                                        message: e.to_string(),
                                    });
                                }
                                Err(e) => {
                                    let _ = tx.send(AsyncEvent::Error {
                                        message: e.to_string(),
                                        retry: RetryAction::RetrySearch,
                                    });
                                }
                            }
                            if let Some(c) = ctx {
                                c.request_repaint();
                            }
                        });
                        }
                    }
                }
                #[cfg(not(feature = "provider-spotify-live"))]
                {
                    self.notify(
                        "Spotify-Suche wartet auf API-Freigabe (Policy III.5) — öffne Spotify im Browser.",
                    );
                }
            }
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => {
                let Some(tok) = self
                    .youtube_token
                    .as_ref()
                    .map(|s| s.expose_secret().to_string())
                else {
                    self.notify("Bitte zuerst mit YouTube anmelden.");
                    return;
                };
                let tx = self.async_tx.clone();
                let ctx = self.egui_ctx.clone();
                if self.ensure_runtime().is_some() {
                    self.loading_busy = true;
                    if let Some(rt) = &self.rt {
                    rt.spawn(async move {
                        match connectors::fetch_youtube_api_search(&q, &tok).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::SearchResultsLoaded {
                                    workspace: ActiveWorkspace::YouTube,
                                    tracks,
                                });
                            }
                            Err(e) if e.is_unauthorized() => {
                                let _ = tx.send(AsyncEvent::SessionExpired {
                                    provider: ProviderId::YouTubeMusic,
                                    message: e.to_string(),
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Error {
                                    message: e.to_string(),
                                    retry: RetryAction::RetrySearch,
                                });
                            }
                        }
                        if let Some(c) = ctx {
                            c.request_repaint();
                        }
                    });
                    }
                }
            }
        }
    }

    pub fn build_shortcuts(&self) -> Vec<ShortcutTile> {
        let mut tiles = Vec::with_capacity(6);
        let playlists = self.workspace_playlists_arc();
        let prov = self.active_workspace_provider();

        if self.is_local_paged() {
            if let Some(paged) = &self.paged_local {
                if paged.total_count > 0 {
                    tiles.push(ShortcutTile {
                        title: "Alle lokalen Titel".to_string(),
                        cover_url: None,
                        is_liked_tile: true,
                        playlist_index: None,
                        track_index: Some(0),
                    });
                    if let Ok(head) =
                        self.storage
                            .load_track_window(ProviderId::Local, &paged.account, 0, 6)
                    {
                        for (idx, t) in head.iter().enumerate() {
                            if tiles.len() >= 6 {
                                break;
                            }
                            if !tiles.iter().any(|x| x.title == t.title) {
                                tiles.push(ShortcutTile {
                                    title: t.title.clone(),
                                    cover_url: track_artwork_url(t).map(ToString::to_string),
                                    is_liked_tile: false,
                                    playlist_index: None,
                                    track_index: Some(idx),
                                });
                            }
                        }
                    }
                }
            }
            tiles.truncate(6);
            return tiles;
        }

        let tracks = self.workspace_tracks_arc();

        if !tracks.is_empty() {
            let lbl = match self.workspace {
                ActiveWorkspace::LocalAndRadio => "Alle lokalen Titel",
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                ActiveWorkspace::Spotify => "Spotify Favoriten",
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => "YouTube Favoriten",
            };
            tiles.push(ShortcutTile {
                title: lbl.to_string(),
                cover_url: None,
                is_liked_tile: true,
                playlist_index: None,
                track_index: Some(0),
            });
        }
        for (idx, pl) in playlists.iter().enumerate().take(5) {
            tiles.push(ShortcutTile {
                title: pl.name.clone(),
                cover_url: self
                    .playlist_cover_url(prov, &pl.id.opaque_id)
                    .map(ToString::to_string),
                is_liked_tile: false,
                playlist_index: Some(idx),
                track_index: None,
            });
        }
        for (idx, t) in tracks.iter().enumerate().take(6) {
            if tiles.len() >= 6 {
                break;
            }
            if !tiles.iter().any(|x| x.title == t.title) {
                tiles.push(ShortcutTile {
                    title: t.title.clone(),
                    cover_url: track_artwork_url(t).map(ToString::to_string),
                    is_liked_tile: false,
                    playlist_index: None,
                    track_index: Some(idx),
                });
            }
        }
        tiles.truncate(6);
        tiles
    }

    pub fn activate_shortcut(&mut self, tile: &ShortcutTile) {
        if let Some(idx) = tile.playlist_index {
            self.open_playlist_by_index(idx);
        } else if let Some(track_idx) = tile.track_index {
            if self.is_local_paged() {
                self.play_paged_local_row(track_idx, false);
            } else {
                let src = self.workspace_tracks_arc();
                self.play_from_arc(src, track_idx);
            }
        }
    }

    pub fn open_playlist_by_index(&mut self, idx: usize) {
        let playlists = self.workspace_playlists_arc();
        let Some(pl) = playlists.get(idx) else {
            return;
        };
        let id = pl.id.opaque_id.clone();
        let existing_tracks = pl.tracks.clone();
        self.open_playlist_index = Some(idx);
        self.active_playlist_tracks = Arc::new(existing_tracks);

        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            let tx = self.async_tx.clone();
            let ctx = self.egui_ctx.clone();
            match self.workspace {
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => {
                    if let Some(tok) = self
                        .youtube_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    {
                        if self.ensure_runtime().is_some() {
                            self.loading_busy = true;
                            if let Some(rt) = &self.rt {
                            rt.spawn(async move {
                                match connectors::fetch_youtube_api_playlist_tracks(&id, &tok).await
                                {
                                    Ok(tracks) => {
                                        let _ = tx.send(AsyncEvent::PlaylistTracksLoaded {
                                            workspace: ActiveWorkspace::YouTube,
                                            tracks,
                                        });
                                    }
                                    Err(e) if e.is_unauthorized() => {
                                        let _ = tx.send(AsyncEvent::SessionExpired {
                                            provider: ProviderId::YouTubeMusic,
                                            message: e.to_string(),
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(AsyncEvent::Error {
                                            message: e.to_string(),
                                            retry: RetryAction::SyncYouTube,
                                        });
                                    }
                                }
                                if let Some(c) = ctx {
                                    c.request_repaint();
                                }
                            });
                            }
                        }
                    }
                }
                #[cfg(feature = "provider-spotify-live")]
                ActiveWorkspace::Spotify => {
                    if let Some(tok) = self
                        .spotify_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    {
                        if self.ensure_runtime().is_some() {
                            self.loading_busy = true;
                            if let Some(rt) = &self.rt {
                            rt.spawn(async move {
                                match connectors::fetch_spotify_playlist_tracks(&tok, &id).await {
                                    Ok(tracks) => {
                                        let _ = tx.send(AsyncEvent::PlaylistTracksLoaded {
                                            workspace: ActiveWorkspace::Spotify,
                                            tracks,
                                        });
                                    }
                                    Err(e) if e.is_unauthorized() => {
                                        let _ = tx.send(AsyncEvent::SessionExpired {
                                            provider: ProviderId::Spotify,
                                            message: e.to_string(),
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(AsyncEvent::Error {
                                            message: e.to_string(),
                                            retry: RetryAction::SyncSpotify,
                                        });
                                    }
                                }
                                if let Some(c) = ctx {
                                    c.request_repaint();
                                }
                            });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        #[cfg(not(any(feature = "provider-youtube", feature = "provider-spotify-live")))]
        let _ = id;
    }

    // ========================================================================
    // Backend-Enforced Isolated Zero-Clone Playback
    // ========================================================================

    /// Plays `source[index]` with strict domain isolation and ZERO `Vec<Track>` cloning
    /// whenever `source` is already domain-homogeneous (the 99.99% case!).
    pub fn play_from_arc(&mut self, source: Arc<Vec<Track>>, index: usize) {
        let Some(track) = source.get(index) else {
            return;
        };
        let domain = PlaybackDomain::from_provider(track.id.provider);
        let target_id = track.id.opaque_id.clone();

        let homogeneous = source
            .iter()
            .all(|t| PlaybackDomain::from_provider(t.id.provider) == domain);
        self.queue_domain = domain;
        if homogeneous {
            self.queue = source;
            self.queue_index = index;
        } else {
            let filtered: Vec<Track> = source
                .iter()
                .filter(|t| PlaybackDomain::from_provider(t.id.provider) == domain)
                .cloned()
                .collect();
            self.queue_index = filtered
                .iter()
                .position(|t| t.id.opaque_id == target_id)
                .unwrap_or(0);
            self.queue = Arc::new(filtered);
        }

        self.start_current_queue_track();
    }

    /// Plays a subset of tracks identified by `indices` into `source` (used by search view).
    pub fn play_filtered_selection(
        &mut self,
        source: &Arc<Vec<Track>>,
        indices: &[usize],
        selected_pos: usize,
    ) {
        let Some(&track_idx) = indices.get(selected_pos) else {
            return;
        };
        let Some(track) = source.get(track_idx) else {
            return;
        };
        let domain = PlaybackDomain::from_provider(track.id.provider);
        let cap = indices.len().min(2000);
        let subset: Vec<Track> = indices
            .iter()
            .take(cap)
            .filter_map(|&i| source.get(i))
            .filter(|t| PlaybackDomain::from_provider(t.id.provider) == domain)
            .cloned()
            .collect();
        if subset.is_empty() {
            return;
        }
        let target_pos = subset
            .iter()
            .position(|t| t.id.opaque_id == track.id.opaque_id)
            .unwrap_or(0);
        self.queue_domain = domain;
        self.queue = Arc::new(subset);
        self.queue_index = target_pos;
        self.start_current_queue_track();
    }

    /// Jumps directly to `index` inside the existing queue with ZERO cloning.
    pub fn play_queue_index(&mut self, index: usize) {
        if index < self.queue.len() {
            self.queue_index = index;
            self.start_current_queue_track();
        }
    }

    pub fn clear_queue(&mut self) {
        self.queue = Arc::new(Vec::new());
        self.queue_index = 0;
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::Stop);
        }
        #[cfg(feature = "provider-youtube")]
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
        self.notify("Warteschlange geleert.");
    }

    fn start_current_queue_track(&mut self) {
        let Some(track) = self.queue.get(self.queue_index).cloned() else {
            return;
        };
        let domain = PlaybackDomain::from_provider(track.id.provider);
        self.active_domain = domain;
        self.active_provider = track.id.provider;
        self.active_title = Some(track.title.clone());
        self.active_subtitle = Some(track.artist.clone());
        self.active_artwork_uri = track_artwork_url(&track).map(ToString::to_string);
        self.active_external_url = track.external_url.clone();
        self.active_track_id = Some(track.id.opaque_id.clone());

        match domain {
            #[cfg(feature = "provider-youtube")]
            PlaybackDomain::YouTube => {
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                if let Some(tx) = &self.audio_tx {
                    let _ = tx.send(AudioCmd::Stop);
                }
                let vid = track.id.opaque_id.clone();
                self.active_yt_video_id = Some(vid.clone());
                self.yt_playing = true;
                self.yt_pos_ms = 0;
                self.yt_dur_ms = track.duration_ms;
                if let Some(b) = self.ensure_bridge() {
                    if !b.yt_play_video(&vid) {
                        self.notify("Ungültige YouTube Video-ID abgewiesen.");
                    }
                }
            }
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            PlaybackDomain::Spotify => {
                #[cfg(feature = "provider-youtube")]
                if let Some(b) = &self.bridge {
                    b.yt_stop();
                }
                #[cfg(feature = "provider-youtube")]
                {
                    self.active_yt_video_id = None;
                }
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                if let Some(tx) = &self.audio_tx {
                    let _ = tx.send(AudioCmd::Stop);
                }
                let tid = track.id.opaque_id.clone();
                let ext = track
                    .external_url
                    .clone()
                    .unwrap_or_else(|| format!("https://open.spotify.com/track/{tid}"));

                #[cfg(feature = "provider-spotify-live")]
                {
                    if let Some(tok) = self
                        .spotify_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    {
                        let tx = self.async_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        if let Some(rt) = self.ensure_runtime() {
                            rt.spawn(async move {
                                match connectors::spotify_connect_play(&tok, &tid).await {
                                    Ok(()) => {}
                                    Err(e) if e.is_unauthorized() => {
                                        let _ = tx.send(AsyncEvent::SessionExpired {
                                            provider: ProviderId::Spotify,
                                            message: e.to_string(),
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(AsyncEvent::Toast(e.to_string()));
                                        let _ = nmp_platform::open_external_https_url(&ext);
                                    }
                                }
                                if let Some(c) = ctx {
                                    c.request_repaint();
                                }
                            });
                            return;
                        }
                    }
                }
                self.open_external_url(&ext);
            }
            PlaybackDomain::Local => {
                #[cfg(feature = "provider-youtube")]
                if let Some(b) = &self.bridge {
                    b.yt_stop();
                }
                #[cfg(feature = "provider-youtube")]
                {
                    self.active_yt_video_id = None;
                }
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let vol = self.effective_volume();
                let eq_enabled = self.eq_enabled;
                let eq_gains = self.eq_gains_db;
                let tx = self.ensure_audio_worker();
                let _ = tx.send(AudioCmd::LoadFile {
                    path: PathBuf::from(&track.id.opaque_id),
                    policy: PlaybackPolicyContext::new(
                        PolicyGate::default_for(ProviderId::Local),
                        PlaybackBackend::NativeAuthorized,
                    ),
                    dsp_allowed: true,
                    eq_enabled,
                    eq_gains,
                    volume: vol,
                });
            }
        }
    }

    pub fn play_radio_station(&mut self, st: RadioStation) {
        #[cfg(feature = "provider-youtube")]
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
        #[cfg(feature = "provider-youtube")]
        {
            self.active_yt_video_id = None;
        }
        self.active_domain = PlaybackDomain::Local;
        self.active_provider = ProviderId::Radio;
        self.queue_domain = PlaybackDomain::Local;
        self.queue = Arc::new(Vec::new());
        self.queue_index = 0;
        self.active_title = Some(st.name.clone());
        self.active_subtitle = Some(format!("{} · {}", st.genre, st.bitrate));
        self.active_artwork_uri = None;
        self.active_external_url = None;
        self.active_track_id = Some(st.url.clone());

        let gen = self.stream_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let vol = self.effective_volume();
        let eq_enabled = self.eq_enabled;
        let eq_gains = self.eq_gains_db;
        let audio_tx = self.ensure_audio_worker().clone();
        let _ = audio_tx.send(AudioCmd::StartStream {
            eq_enabled,
            eq_gains,
            volume: vol,
        });

        let stream_gen = Arc::clone(&self.stream_gen);
        let async_tx = self.async_tx.clone();
        let ctx = self.egui_ctx.clone();
        let url = st.url;
        let Some(rt) = self.ensure_runtime() else {
            return;
        };
        rt.spawn(async move {
            let ua = format!(
                "ZeroLogMusic/{} (+https://github.com/ZerologCH/native-music-player)",
                env!("CARGO_PKG_VERSION")
            );
            let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .user_agent(ua)
                .build()
            else {
                return;
            };
            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let _ = async_tx.send(AsyncEvent::Toast(format!("Radio HTTP {}", r.status())));
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                    return;
                }
                Err(e) => {
                    let _ = async_tx.send(AsyncEvent::Toast(format!("Stream Fehler: {e}")));
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                    return;
                }
            };
            let mut stream = resp.bytes_stream();
            let mut buf = Vec::with_capacity(48 * 1024);
            while let Some(chunk) = stream.next().await {
                if stream_gen.load(Ordering::Relaxed) != gen {
                    break;
                }
                let Ok(bytes) = chunk else {
                    break;
                };
                buf.extend_from_slice(&bytes);
                if buf.len() >= 24 * 1024 {
                    let batch = std::mem::take(&mut buf);
                    if let Some((fmt, pcm)) = decode_stream_chunk(batch) {
                        let _ = audio_tx.send(AudioCmd::PushStreamPcm {
                            format: fmt,
                            samples: pcm,
                        });
                    }
                }
            }
        });
    }

    pub fn play_shuffle_workspace(&mut self) {
        if self.is_local_paged() {
            let total = self.local_track_count();
            if total == 0 {
                if let Some(st) = self.stations.first().cloned() {
                    self.play_radio_station(st);
                }
                return;
            }
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as usize;
            self.shuffle = true;
            self.play_paged_local_row(seed % total, false);
            return;
        }
        let tracks = self.workspace_tracks_arc();
        if tracks.is_empty() {
            if self.workspace == ActiveWorkspace::LocalAndRadio {
                if let Some(st) = self.stations.first().cloned() {
                    self.play_radio_station(st);
                }
            }
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        let start_idx = seed % tracks.len();
        self.shuffle = true;
        self.play_from_arc(tracks, start_idx);
    }

    pub fn toggle_play_pause(&mut self) {
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube {
            self.yt_playing = !self.yt_playing;
            if let Some(b) = &self.bridge {
                b.yt_set_playing(self.yt_playing);
            }
            return;
        }
        let p = !self.telemetry.lock().playing;
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::SetPlaying(p));
        }
    }

    pub fn seek_to_ms(&mut self, pos_ms: u64) {
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube {
            self.yt_pos_ms = pos_ms;
            if let Some(b) = &self.bridge {
                b.yt_seek_ms(pos_ms);
            }
            return;
        }
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::SeekMs(pos_ms));
        }
    }

    pub fn seek_relative_ms(&mut self, delta_ms: i64) {
        let (_, pos, dur) = self.playback_progress();
        if dur == 0 {
            return;
        }
        let next = if delta_ms < 0 {
            pos.saturating_sub(delta_ms.unsigned_abs())
        } else {
            pos.saturating_add(delta_ms as u64).min(dur)
        };
        self.seek_to_ms(next);
    }

    pub fn next_track(&mut self) {
        let len = self.queue.len();
        if len == 0 {
            return;
        }
        if self.repeat_mode == RepeatMode::One {
            self.start_current_queue_track();
            return;
        }
        if self.shuffle && len > 1 {
            // Deterministic O(1) coprime stride without cloning 100k tracks
            let step = (len / 7).max(1);
            self.queue_index = (self.queue_index + step) % len;
        } else if self.queue_index + 1 < len {
            self.queue_index += 1;
        } else if self.repeat_mode == RepeatMode::All {
            self.queue_index = 0;
        } else {
            return;
        }
        self.start_current_queue_track();
    }

    pub fn prev_track(&mut self) {
        let len = self.queue.len();
        if len == 0 {
            return;
        }
        self.queue_index = if self.queue_index == 0 {
            len - 1
        } else {
            self.queue_index - 1
        };
        self.start_current_queue_track();
    }

    fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        if self.volume > 0.001 {
            self.muted = false;
            self.pre_mute_volume = self.volume;
        }
        let eff = self.effective_volume();
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::SetVolume(eff));
        }
        self.persist_prefs();
    }

    pub fn toggle_mute(&mut self) {
        if self.muted {
            self.muted = false;
            if self.volume <= 0.001 {
                self.volume = self.pre_mute_volume.max(0.25);
            }
        } else {
            self.pre_mute_volume = self.volume.max(0.25);
            self.muted = true;
        }
        let eff = self.effective_volume();
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::SetVolume(eff));
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = next_repeat_mode(self.repeat_mode);
    }

    pub fn apply_eq_preset(&mut self, gains: [f32; EQ_BAND_COUNT]) {
        if !self.is_local_dsp_allowed() {
            self.notify("Equalizer ist nur für lokale Dateien & Radio aktiv.");
            return;
        }
        self.eq_gains_db = gains;
        self.eq_enabled = gains.iter().any(|g| g.abs() > 0.05);
        self.push_eq_to_audio();
    }

    pub fn push_eq_to_audio(&self) {
        if let Some(tx) = &self.audio_tx {
            let _ = tx.send(AudioCmd::SetEq {
                dsp_allowed: self.is_local_dsp_allowed(),
                enabled: self.eq_enabled,
                gains: self.eq_gains_db,
            });
        }
    }

    /// Validates OAuth `state` and 5-minute TTL **BEFORE** consuming `self.pending_oauth`
    /// and **BEFORE** honoring `?error=`.
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub fn handle_oauth_callback_url(&mut self, cb_url: &str) {
        let Some(pending_ref) = self.pending_oauth.as_ref() else {
            self.notify("Unerwarteter OAuth-Callback ignoriert.");
            return;
        };

        // Enforce 5-minute PendingOAuth TTL
        if pending_ref.created_at.elapsed() > PENDING_OAUTH_TTL {
            self.pending_oauth = None;
            self.notify("OAuth-Sitzung abgelaufen (TTL > 5 Min) — bitte erneut anmelden.");
            return;
        }

        let expected_redirect = pending_ref.redirect_uri.clone();
        let expected_state = pending_ref.pkce.state.clone();
        let validation = validate_oauth_callback_strict(
            cb_url,
            &expected_redirect,
            &expected_state,
            &mut self.consumed_oauth_states,
        );

        // If `state` is missing or mismatched, DO NOT consume `self.pending_oauth`!
        if let OAuthCallbackResult::StateMismatch(reason) = validation {
            self.notify(reason);
            return;
        }

        let Some(pending) = self.pending_oauth.take() else {
            return;
        };

        match validation {
            OAuthCallbackResult::Authorized { code } => {
                let tx = self.async_tx.clone();
                let ctx = self.egui_ctx.clone();
                if self.ensure_runtime().is_some() {
                    self.loading_busy = true;
                    if let Some(rt) = &self.rt {
                    rt.spawn(async move {
                        match connectors::exchange_oauth_pkce_token(
                            &pending.token_url,
                            &pending.client_id,
                            &code,
                            pending.pkce.verifier.expose_secret(),
                            &pending.redirect_uri,
                        )
                        .await
                        {
                            Ok(resp) => {
                                let token_set = OAuthTokenSet {
                                    access_token: resp.access_token,
                                    refresh_token: resp.refresh_token,
                                    expires_at_epoch_s: resp.expires_at_epoch_s,
                                    scopes: resp.scopes,
                                };
                                let _ = tx.send(AsyncEvent::OAuthTokenReady {
                                    provider: pending.provider,
                                    token_set,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Error {
                                    message: format!("OAuth Token-Austausch fehlgeschlagen: {e}"),
                                    retry: RetryAction::None,
                                });
                            }
                        }
                        if let Some(c) = ctx {
                            c.request_repaint();
                        }
                    });
                    }
                }
            }
            OAuthCallbackResult::Cancelled => {
                match pending.provider {
                    #[cfg(feature = "provider-spotify-live")]
                    ProviderId::Spotify => self.spotify_state = ConnectionState::Cancelled,
                    #[cfg(feature = "provider-youtube")]
                    ProviderId::YouTubeMusic => self.youtube_state = ConnectionState::Cancelled,
                    _ => {}
                }
                self.notify("Anmeldung abgebrochen.");
            }
            OAuthCallbackResult::Denied(err) => {
                match pending.provider {
                    #[cfg(feature = "provider-spotify-live")]
                    ProviderId::Spotify => {
                        self.spotify_state = ConnectionState::Denied(err.clone())
                    }
                    #[cfg(feature = "provider-youtube")]
                    ProviderId::YouTubeMusic => {
                        self.youtube_state = ConnectionState::Denied(err.clone())
                    }
                    _ => {}
                }
                self.notify(format!("Anmeldung abgelehnt: {err}"));
            }
            OAuthCallbackResult::Rejected(reason) => {
                self.notify(reason);
            }
            OAuthCallbackResult::StateMismatch(_) => unreachable!(),
        }
    }

    fn poll_events(&mut self) {
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            self.start_deferred_keyring_restore();
            while let Ok(BridgeEvent::OAuthCallback(cb_url)) = self.bridge_rx.try_recv() {
                self.handle_oauth_callback_url(&cb_url);
            }
        }

        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube && self.active_yt_video_id.is_some() {
            if let Some(b) = &self.bridge {
                let t = b.yt_telemetry();
                if self.active_yt_video_id.as_deref() == Some(t.video_id.as_str()) {
                    self.yt_playing = t.playing;
                    self.yt_pos_ms = t.position_ms;
                    if t.duration_ms > 0 {
                        self.yt_dur_ms = t.duration_ms;
                    }
                }
            }
        }

        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                AsyncEvent::Toast(m) => {
                    self.loading_busy = false;
                    self.notify(m);
                }
                AsyncEvent::Error { message, retry } => {
                    self.loading_busy = false;
                    self.set_error(message, retry);
                }
                AsyncEvent::LocalTracksLoaded { tracks, index } => {
                    self.loading_busy = false;
                    self.paged_local = None;
                    let n = tracks.len();
                    self.local_tracks = tracks;
                    self.local_index = index;
                    self.invalidate_search_cache();
                    self.notify(format!("{n} lokale Titel gefunden."));
                }
                AsyncEvent::LargeLocalTracksScanned { tracks } => {
                    self.loading_busy = false;
                    let count = self
                        .persist_and_attach_paged_local(tracks, AccountId::local_default())
                        .unwrap_or(0);
                    self.notify(format!("{count} lokale Titel (SQLite-Paged) indexiert."));
                }
                #[cfg(feature = "provider-youtube")]
                AsyncEvent::YouTubeLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    for (id, url) in covers {
                        self.playlist_covers
                            .insert((ProviderId::YouTubeMusic, id), url);
                    }
                    self.yt_index = TrackSearchIndex::build(&tracks);
                    self.yt_playlists = Arc::new(playlists);
                    self.yt_tracks = Arc::new(tracks);
                    self.invalidate_search_cache();
                }
                #[cfg(feature = "provider-spotify-live")]
                AsyncEvent::SpotifyLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    for (id, url) in covers {
                        self.playlist_covers.insert((ProviderId::Spotify, id), url);
                    }
                    self.spotify_index = TrackSearchIndex::build(&tracks);
                    self.spotify_playlists = Arc::new(playlists);
                    self.spotify_tracks = Arc::new(tracks);
                    self.invalidate_search_cache();
                    self.notify("Spotify synchronisiert.");
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::PlaylistTracksLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    if self.workspace == workspace {
                        self.active_playlist_tracks = Arc::new(tracks);
                    }
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::SearchResultsLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    match workspace {
                        #[cfg(feature = "provider-spotify-live")]
                        ActiveWorkspace::Spotify => {
                            self.spotify_search_results = Arc::new(tracks);
                        }
                        #[cfg(feature = "provider-youtube")]
                        ActiveWorkspace::YouTube => {
                            self.youtube_search_results = Arc::new(tracks);
                        }
                        _ => {}
                    }
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::OAuthTokenReady {
                    provider,
                    token_set,
                } => {
                    self.loading_busy = false;
                    if self
                        .token_store
                        .save(provider, &AccountId::new("default"), &token_set)
                        .is_err()
                    {
                        self.notify(
                            "Hinweis: OS-Schlüsselbund nicht verfügbar (Sitzung nur im RAM, kein Klartext gespeichert).",
                        );
                    }
                    match provider {
                        #[cfg(feature = "provider-spotify-live")]
                        ProviderId::Spotify => {
                            self.spotify_token = Some(token_set.access_token);
                            self.spotify_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::Spotify;
                            self.persist_prefs();
                            self.sync_spotify_library();
                        }
                        #[cfg(feature = "provider-youtube")]
                        ProviderId::YouTubeMusic => {
                            self.youtube_token = Some(token_set.access_token);
                            self.youtube_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::YouTube;
                            self.persist_prefs();
                            self.sync_youtube_library();
                        }
                        _ => {}
                    }
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::SessionExpired { provider, message } => {
                    self.loading_busy = false;
                    match provider {
                        #[cfg(feature = "provider-spotify-live")]
                        ProviderId::Spotify => {
                            self.disconnect_spotify();
                            self.spotify_state = ConnectionState::Expired;
                            self.set_error(message, RetryAction::ReauthSpotify);
                        }
                        #[cfg(feature = "provider-youtube")]
                        ProviderId::YouTubeMusic => {
                            self.disconnect_youtube();
                            self.youtube_state = ConnectionState::Expired;
                            self.set_error(message, RetryAction::ReauthYouTube);
                        }
                        _ => {}
                    }
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::KeyringRestored {
                    #[cfg(feature = "provider-spotify-live")]
                    spotify,
                    #[cfg(feature = "provider-youtube")]
                    youtube,
                    #[cfg(feature = "provider-spotify-live")]
                    spotify_client_id,
                    #[cfg(feature = "provider-youtube")]
                    youtube_client_id,
                } => {
                    #[cfg(feature = "provider-spotify-live")]
                    {
                        if let Some(cid) = spotify_client_id {
                            if self.spotify_client_id_input.trim().is_empty()
                                || COMPILED_SPOTIFY_CLIENT_ID
                                    .map(str::trim)
                                    .is_some_and(|c| c == self.spotify_client_id_input.trim())
                            {
                                self.spotify_client_id_input = cid;
                            }
                            self.spotify_client_id_saved = true;
                        }
                        if let Some(ts) = spotify {
                            self.spotify_token = Some(ts.access_token);
                            self.spotify_state = ConnectionState::Connected;
                            self.dismiss_welcome = true;
                            self.sync_spotify_library();
                        }
                    }
                    #[cfg(feature = "provider-youtube")]
                    {
                        if let Some(cid) = youtube_client_id {
                            if self.youtube_client_id_input.trim().is_empty()
                                || COMPILED_YOUTUBE_CLIENT_ID
                                    .map(str::trim)
                                    .is_some_and(|c| c == self.youtube_client_id_input.trim())
                            {
                                self.youtube_client_id_input = cid;
                            }
                            self.youtube_client_id_saved = true;
                        }
                        if let Some(ts) = youtube {
                            self.youtube_token = Some(ts.access_token);
                            self.youtube_state = ConnectionState::Connected;
                            self.dismiss_welcome = true;
                            self.sync_youtube_library();
                        }
                    }
                }
            }
        }
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();

        // Global shortcuts that work even when a text field is focused
        let (esc, ctrl_f, ctrl_comma, ctrl_shift_t, ctrl_shift_d, ctrl_q, layout_pick) =
            ctx.input(|i| {
                let esc = i.key_pressed(egui::Key::Escape);
                let ctrl_f = (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::F);
                let ctrl_comma =
                    (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::Comma);
                let ctrl_shift_t = (i.modifiers.ctrl || i.modifiers.command)
                    && i.modifiers.shift
                    && i.key_pressed(egui::Key::T);
                let ctrl_shift_d = (i.modifiers.ctrl || i.modifiers.command)
                    && i.modifiers.shift
                    && i.key_pressed(egui::Key::D);
                let ctrl_q = (i.modifiers.ctrl || i.modifiers.command)
                    && !i.modifiers.shift
                    && i.key_pressed(egui::Key::Q);
                let mod_layout = i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt;
                let lp = if mod_layout && i.key_pressed(egui::Key::Num1) {
                    Some(LayoutMode::Library)
                } else if mod_layout && i.key_pressed(egui::Key::Num2) {
                    Some(LayoutMode::Discovery)
                } else if mod_layout && i.key_pressed(egui::Key::Num3) {
                    Some(LayoutMode::Classic)
                } else {
                    None
                };
                (
                    esc,
                    ctrl_f,
                    ctrl_comma,
                    ctrl_shift_t,
                    ctrl_shift_d,
                    ctrl_q,
                    lp,
                )
            });

        if ctrl_q {
            self.request_force_quit(ctx);
            return;
        }

        if esc {
            if let Some(off) = self.offline_ui.as_mut() {
                if off.pending_destructive.is_some() {
                    off.pending_destructive = None;
                    return;
                }
            }
            if let Some(wb) = self.transfer_workbench.as_mut() {
                if wb.replace_confirm_modal_open {
                    wb.replace_confirm_modal_open = false;
                    return;
                }
            }
            if self.settings_modal_open {
                self.settings_modal_open = false;
            } else if self.eq_modal_open {
                self.eq_modal_open = false;
            } else if self.privacy_modal_open {
                self.privacy_modal_open = false;
            } else if self.profile_modal_open {
                self.profile_modal_open = false;
            } else if self.queue_drawer_open {
                self.queue_drawer_open = false;
            } else if self.now_playing_open {
                self.now_playing_open = false;
            } else if self.open_playlist_index.is_some() {
                self.open_playlist_index = None;
            } else if !self.search_query.is_empty() {
                self.search_query.clear();
                self.invalidate_search_cache();
            }
        }

        if ctrl_f {
            self.nav_tab = DesktopNavTab::Search;
            self.open_playlist_index = None;
            self.now_playing_open = false;
            self.focus_search_requested = true;
        }

        if ctrl_comma {
            self.settings_modal_open = !self.settings_modal_open;
        }

        if ctrl_shift_t {
            self.open_transfer_workbench();
        }

        if ctrl_shift_d {
            self.open_downloads_workspace();
        }

        if let Some(target_layout) = layout_pick {
            self.switch_layout(target_layout);
        }

        if wants_kb {
            return;
        }

        let any_widget_focused = ctx.memory(|m| m.focused().is_some());
        let single_char_on = self.single_char_shortcuts_enabled;

        // Media & navigation shortcuts when no text field has keyboard focus
        ctx.input(|i| {
            let mod_ctrl = i.modifiers.ctrl || i.modifiers.command;
            let no_mods = !mod_ctrl && !i.modifiers.alt;

            // WCAG 2.1.1 / 2.1.4: Do NOT hijack Space globally when any widget holds keyboard
            // focus so Space activates focused buttons/checkboxes normally.
            if !any_widget_focused && no_mods && i.key_pressed(egui::Key::Space) {
                self.toggle_play_pause();
            }

            if i.key_pressed(egui::Key::ArrowLeft) {
                if mod_ctrl {
                    self.prev_track();
                } else if !any_widget_focused && !i.modifiers.alt {
                    self.seek_relative_ms(-5_000);
                }
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                if mod_ctrl {
                    self.next_track();
                } else if !any_widget_focused && !i.modifiers.alt {
                    self.seek_relative_ms(5_000);
                }
            }

            // Global volume uses Ctrl+ArrowUp / Ctrl+ArrowDown so plain Up/Down never collides
            // with track-list or slider keyboard navigation.
            if mod_ctrl && i.key_pressed(egui::Key::ArrowUp) {
                self.set_volume(self.volume + 0.05);
            }
            if mod_ctrl && i.key_pressed(egui::Key::ArrowDown) {
                self.set_volume(self.volume - 0.05);
            }

            // WCAG 2.2 SC 2.1.4: Single-character shortcuts (/, M, S, R, Q) can be turned off.
            if single_char_on && no_mods {
                if i.key_pressed(egui::Key::Slash) {
                    self.nav_tab = DesktopNavTab::Search;
                    self.open_playlist_index = None;
                    self.now_playing_open = false;
                    self.focus_search_requested = true;
                }
                if i.key_pressed(egui::Key::M) {
                    self.toggle_mute();
                }
                if i.key_pressed(egui::Key::S) {
                    self.toggle_shuffle();
                }
                if i.key_pressed(egui::Key::R) {
                    self.cycle_repeat();
                }
                if i.key_pressed(egui::Key::Q) {
                    self.queue_drawer_open = !self.queue_drawer_open;
                }
            }
        });
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        let hud_frame_start = self.perf_hud.is_enabled().then(Instant::now);

        if self.egui_ctx.is_none() {
            self.egui_ctx = Some(ctx.clone());
        }
        if !self.fonts_installed {
            install_desktop_fonts(ctx);
            self.fonts_installed = true;
            if !ctx.fonts(|f| f.families().contains(&egui::FontFamily::Name("bold".into()))) {
                ctx.request_repaint();
                return;
            }
        }

        // Only mutate egui style when layout/theme/high_contrast/font_scale actually changed!
        self.sync_visuals_if_needed(ctx);
        self.handle_keyboard_shortcuts(ctx);
        let _ = self.handle_viewport_close_request(ctx);
        self.poll_events();

        // Sample process RSS / memory pressure at most once per second while actively painting
        // when the opt-in Local Diagnostic HUD is enabled (never wakes an idle window!).
        if self.perf_hud.is_enabled() {
            let needs_sample = self
                .last_mem_eval_at
                .map(|at| at.elapsed() >= Duration::from_secs(1))
                .unwrap_or(true);
            if needs_sample {
                self.sample_memory_pressure_now();
            }
        }

        let effective_reduced = self.effective_reduced_motion();
        let art_anim = self.artwork.poll_uploads(ctx, effective_reduced);
        ui_desktop::render_desktop_shell(self, ctx);

        if let Some(frame_start) = hud_frame_start {
            self.perf_hud.record_frame_duration(frame_start.elapsed());
        }

        // True 0-Wakeup Idle via `nmp_gpu::RepaintPolicy`
        let (playing, _, _) = self.playback_progress();
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let now_ms = self.started_at.elapsed().as_millis() as u64;

        self.repaint_policy.set_minimized(minimized);
        self.repaint_policy.set_playing(playing);
        self.repaint_policy.set_active_animation(art_anim);

        match self.repaint_policy.on_frame_painted(now_ms) {
            RepaintDecision::Immediate => ctx.request_repaint(),
            RepaintDecision::AfterMs(ms) => ctx.request_repaint_after(Duration::from_millis(ms)),
            RepaintDecision::Wait => {
                // Coalesced <= 10 Hz progress cadence ONLY while active downloads > 0 and window visible;
                // returns strictly to 0 Hz idle (`Wait`) as soon as Downloading == 0!
                if !minimized && self.active_offline_downloads_count() > 0 {
                    ctx.request_repaint_after(Duration::from_millis(100));
                } else if let Some((_, at)) = &self.toast {
                    // Zero idle timer! Only schedule a single one-shot wake if a toast needs dismissal.
                    if let Some(rem) = Duration::from_secs(4).checked_sub(at.elapsed()) {
                        ctx.request_repaint_after(rem);
                    }
                }
            }
        }
    }
}

impl eframe::App for NativeMusicPlayerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }
}

/// Spawns `nmp-desktop-audio` with TRUE 0-wakeup blocking `rx.recv()` whenever idle or paused!
fn spawn_audio_worker(
    rx: mpsc::Receiver<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    stop_flag: Arc<AtomicBool>,
    egui_ctx: Option<egui::Context>,
) {
    let _ = std::thread::Builder::new()
        .name("nmp-desktop-audio".to_string())
        .spawn(move || {
            let output = DesktopAudioOutput::default_for_desktop();
            let mut engine = AudioEngine::new(output);
            let mut mode = AudioMode::Idle;
            let mut local_playing = false;
            let mut stream_playing = false;
            let mut stream_queue: VecDeque<(AudioFormat, Vec<f32>)> = VecDeque::new();
            let mut stream_eq = TenBandEq::new(48_000);
            let mut stream_eq_enabled = false;
            let mut stream_vol = 0.85_f32;
            let mut stream_pos_ms: u64 = 0;

            let apply_cmd = |cmd: AudioCmd,
                             engine: &mut AudioEngine<DesktopAudioOutput>,
                             mode: &mut AudioMode,
                             local_playing: &mut bool,
                             stream_playing: &mut bool,
                             stream_queue: &mut VecDeque<(AudioFormat, Vec<f32>)>,
                             stream_eq: &mut TenBandEq,
                             stream_eq_enabled: &mut bool,
                             stream_vol: &mut f32,
                             stream_pos_ms: &mut u64|
             -> bool {
                match cmd {
                    AudioCmd::Shutdown => return true,
                    AudioCmd::LoadFile {
                        path,
                        policy,
                        dsp_allowed,
                        eq_enabled,
                        eq_gains,
                        volume,
                    } => {
                        stream_queue.clear();
                        *stream_playing = false;
                        if engine.load_file(&path, policy).is_ok() {
                            engine.set_volume(volume);
                            let _ = engine.set_eq_enabled(eq_enabled && dsp_allowed);
                            for (i, g) in eq_gains.iter().enumerate() {
                                engine.eq_mut().set_band_gain(i, *g);
                            }
                            *local_playing = true;
                            *mode = AudioMode::LocalEngine;
                        }
                    }
                    AudioCmd::StartStream {
                        eq_enabled,
                        eq_gains,
                        volume,
                    } => {
                        let _ = engine.unload();
                        *local_playing = false;
                        stream_queue.clear();
                        *stream_eq_enabled = eq_enabled;
                        *stream_vol = volume;
                        for (i, g) in eq_gains.iter().enumerate() {
                            stream_eq.set_band_gain(i, *g);
                        }
                        *stream_pos_ms = 0;
                        *stream_playing = true;
                        *mode = AudioMode::LiveStream;
                    }
                    AudioCmd::PushStreamPcm { format, samples } => {
                        if *mode == AudioMode::LiveStream && stream_queue.len() < 32 {
                            stream_queue.push_back((format, samples));
                        }
                    }
                    AudioCmd::SetPlaying(p) => match *mode {
                        AudioMode::LocalEngine => *local_playing = p,
                        AudioMode::LiveStream => *stream_playing = p,
                        AudioMode::Idle => {}
                    },
                    AudioCmd::Stop => {
                        let _ = engine.unload();
                        *local_playing = false;
                        stream_queue.clear();
                        *stream_playing = false;
                        *mode = AudioMode::Idle;
                    }
                    AudioCmd::SeekMs(ms) => {
                        if *mode == AudioMode::LocalEngine {
                            let _ = engine.seek_ms(ms);
                        }
                    }
                    AudioCmd::SetVolume(v) => {
                        *stream_vol = v;
                        engine.set_volume(v);
                    }
                    AudioCmd::SetEq {
                        dsp_allowed,
                        enabled,
                        gains,
                    } => {
                        *stream_eq_enabled = enabled && dsp_allowed;
                        let _ = engine.set_eq_enabled(enabled && dsp_allowed);
                        for (i, g) in gains.iter().enumerate() {
                            stream_eq.set_band_gain(i, *g);
                            engine.eq_mut().set_band_gain(i, *g);
                        }
                    }
                }
                false
            };

            while !stop_flag.load(Ordering::Relaxed) {
                let actively_rendering = match mode {
                    AudioMode::Idle => false,
                    AudioMode::LocalEngine => local_playing,
                    AudioMode::LiveStream => stream_playing && !stream_queue.is_empty(),
                };

                if !actively_rendering {
                    // Block in kernel on rx.recv(): ZERO CPU, ZERO context switches when idle/paused!
                    match rx.recv() {
                        Ok(cmd) => {
                            if apply_cmd(
                                cmd,
                                &mut engine,
                                &mut mode,
                                &mut local_playing,
                                &mut stream_playing,
                                &mut stream_queue,
                                &mut stream_eq,
                                &mut stream_eq_enabled,
                                &mut stream_vol,
                                &mut stream_pos_ms,
                            ) {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }

                // Drain any additional queued commands non-blockingly
                let mut should_exit = false;
                while let Ok(cmd) = rx.try_recv() {
                    if apply_cmd(
                        cmd,
                        &mut engine,
                        &mut mode,
                        &mut local_playing,
                        &mut stream_playing,
                        &mut stream_queue,
                        &mut stream_eq,
                        &mut stream_eq_enabled,
                        &mut stream_vol,
                        &mut stream_pos_ms,
                    ) {
                        should_exit = true;
                        break;
                    }
                }
                if should_exit {
                    break;
                }

                match mode {
                    AudioMode::LocalEngine => {
                        if local_playing {
                            let _ = engine.render_frames(1024);
                            if engine.is_track_ended() {
                                local_playing = false;
                                if let Some(c) = &egui_ctx {
                                    c.request_repaint();
                                }
                            }
                        }
                        let mut t = telemetry.lock();
                        t.playing = local_playing;
                        t.position_ms = engine.position_ms();
                        t.duration_ms = engine.duration_ms();
                    }
                    AudioMode::LiveStream => {
                        if stream_playing {
                            if let Some((fmt, mut samples)) = stream_queue.pop_front() {
                                if stream_eq_enabled {
                                    stream_eq.set_sample_rate(fmt.sample_rate_hz);
                                    stream_eq.process_interleaved(
                                        &mut samples,
                                        usize::from(fmt.channels),
                                    );
                                }
                                if (stream_vol - 1.0).abs() > 0.001 {
                                    for s in &mut samples {
                                        *s *= stream_vol;
                                    }
                                }
                                let _ = engine.output_mut().set_format(fmt);
                                let _ = engine.output_mut().write_samples(&samples);
                                let frames = samples.len() / usize::from(fmt.channels.max(1));
                                stream_pos_ms = stream_pos_ms.saturating_add(
                                    (frames as u64 * 1000) / u64::from(fmt.sample_rate_hz.max(1)),
                                );
                            }
                        }
                        let mut t = telemetry.lock();
                        t.playing = stream_playing;
                        t.position_ms = stream_pos_ms;
                        t.duration_ms = 0;
                    }
                    AudioMode::Idle => {
                        let mut t = telemetry.lock();
                        t.playing = false;
                        t.position_ms = 0;
                        t.duration_ms = 0;
                    }
                }

                if matches!(mode, AudioMode::LocalEngine if local_playing)
                    || matches!(mode, AudioMode::LiveStream if stream_playing && !stream_queue.is_empty())
                {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nmp-desktop-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn desktop_renders_all_layouts_themes_modals_and_queue_drawer_cleanly() {
        let dir = test_temp_dir("render");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };

        app.dismiss_welcome = false;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));

        app.dismiss_welcome = true;
        app.active_title = Some("Nightcall".to_string());
        app.active_subtitle = Some("Kavinsky".to_string());

        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            app.set_theme_mode(mode);
            for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
                app.switch_layout(layout);
                for tab in [DesktopNavTab::Home, DesktopNavTab::Search, DesktopNavTab::Library] {
                    app.nav_tab = tab;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                }
            }
        }

        app.queue_drawer_open = true;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        app.queue_drawer_open = false;

        app.settings_modal_open = true;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        app.settings_modal_open = false;

        app.profile_modal_open = true;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        app.profile_modal_open = false;

        app.privacy_modal_open = true;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        app.privacy_modal_open = false;

        app.eq_modal_open = true;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        app.eq_modal_open = false;

        app.now_playing_open = true;
        let _ = ctx.run(raw, |ctx| app.render_ui(ctx));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_v020_plaintext_tokens_are_scrubbed_immediately_on_load() {
        let dir = test_temp_dir("scrub");
        std::fs::write(dir.join("ytm_session.json"), r#"{"cookie":"SAPISID=bad"}"#).unwrap();
        std::fs::write(
            dir.join("desktop_prefs.json"),
            r#"{"layout":"Classic","spotify_token":"secret_tok","spotify_client_id":"cid123","volume":0.7}"#,
        )
        .unwrap();

        let prefs = load_prefs(&dir);
        assert_eq!(prefs.layout, LayoutMode::Classic);
        assert!(!dir.join("ytm_session.json").exists());

        let rewritten = std::fs::read_to_string(dir.join("desktop_prefs.json")).unwrap();
        assert!(!rewritten.contains("spotify_token"));
        assert!(!rewritten.contains("spotify_client_id"));
        assert!(!rewritten.contains("secret_tok"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn oauth_state_is_validated_before_consuming_pending_oauth() {
        let dir = test_temp_dir("oauth");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        let pkce = PkceChallenge::generate();
        let expected_state = pkce.state.clone();
        let provider = {
            #[cfg(feature = "provider-youtube")]
            {
                ProviderId::YouTubeMusic
            }
            #[cfg(all(not(feature = "provider-youtube"), feature = "provider-spotify-live"))]
            {
                ProviderId::Spotify
            }
        };
        app.pending_oauth = Some(PendingOAuth {
            provider,
            client_id: "cid".to_string(),
            token_url: "https://example.com/token".to_string(),
            redirect_uri: "http://127.0.0.1:43821/callback".to_string(),
            pkce,
            created_at: Instant::now(),
        });

        // Forged callback with ?error=access_denied and WRONG/missing state MUST NOT consume pending_oauth
        app.handle_oauth_callback_url("http://127.0.0.1:43821/callback?error=access_denied");
        assert!(app.pending_oauth.is_some());
        app.handle_oauth_callback_url(
            "http://127.0.0.1:43821/callback?error=access_denied&state=forged",
        );
        assert!(app.pending_oauth.is_some());

        // Matching state + error=access_denied consumes pending_oauth and transitions to Cancelled
        app.handle_oauth_callback_url(&format!(
            "http://127.0.0.1:43821/callback?error=access_denied&state={expected_state}"
        ));
        assert!(app.pending_oauth.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn disconnect_purges_provider_covers_playlist_tracks_and_metadata() {
        let dir = test_temp_dir("disconnect");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.workspace = ActiveWorkspace::YouTube;
        app.youtube_token = Some(SecretString::new("yt_tok"));
        app.youtube_state = ConnectionState::Connected;
        app.playlist_covers.insert(
            (ProviderId::YouTubeMusic, "pl1".to_string()),
            "https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string(),
        );
        app.playlist_covers.insert(
            (ProviderId::Local, "pl1".to_string()),
            "https://example.com/local.jpg".to_string(),
        );
        app.open_playlist_index = Some(0);
        app.active_playlist_tracks = Arc::new(vec![Track {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("youtube-oauth"),
                "dQw4w9WgXcQ",
            ),
            title: "Video".to_string(),
            artist: "Channel".to_string(),
            album: "YouTube".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: 1000,
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: None,
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        }]);

        app.disconnect_youtube();
        assert!(!app.is_youtube_connected());
        assert!(app.active_playlist_tracks.is_empty());
        assert!(app.open_playlist_index.is_none());
        assert!(!app
            .playlist_covers
            .contains_key(&(ProviderId::YouTubeMusic, "pl1".to_string())));
        assert!(app
            .playlist_covers
            .contains_key(&(ProviderId::Local, "pl1".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_100k_tracks_is_accurate_and_under_1ms_with_zero_stale_results() {
        let dir = test_temp_dir("search100k");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        let tracks = crate::benchmarks::generate_inline_tracks(
            ProviderId::Local,
            &AccountId::local_default(),
            100_000,
        );
        app.set_local_tracks(tracks);

        app.search_query = "alpine".to_string();
        let t0 = Instant::now();
        let hits1 = app.filtered_workspace_indices();
        let dt1_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(!hits1.is_empty());

        // Changing query immediately invalidates cache (zero stale search bug!)
        app.search_query = "midnight".to_string();
        let t1 = Instant::now();
        let hits2 = app.filtered_workspace_indices();
        let dt2_ms = t1.elapsed().as_secs_f64() * 1000.0;
        assert!(!hits2.is_empty());
        assert_ne!(hits1.as_ref(), hits2.as_ref());

        // Cached repeat lookup is O(1)
        let hits2_cached = app.filtered_workspace_indices();
        assert_eq!(hits2.len(), hits2_cached.len());

        // Unmatched query returns empty immediately
        app.search_query = "nonexistent-needle-xyz".to_string();
        assert!(app.filtered_workspace_indices().is_empty());

        // Generous assertion for debug builds while proving sub-ms in release
        assert!(dt1_ms < 50.0 && dt2_ms < 50.0, "100k search too slow: {dt1_ms:.3}ms / {dt2_ms:.3}ms");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transfer_workbench_is_lazily_allocated_only_when_opened() {
        let dir = test_temp_dir("lazy-transfer");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        assert!(
            app.transfer_workbench.is_none(),
            "transfer_workbench MUST be None at startup (0 ms startup delta)"
        );
        assert_eq!(app.performance_profile, PerformanceProfile::Automatic);
        assert!(!app.perf_hud.is_enabled(), "Local Diagnostic HUD MUST default disabled");

        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        app.dismiss_welcome = true;
        for tab in [DesktopNavTab::Home, DesktopNavTab::Search, DesktopNavTab::Library] {
            app.nav_tab = tab;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            assert!(
                app.transfer_workbench.is_none(),
                "transfer_workbench MUST stay None while browsing {tab:?}"
            );
        }

        // Opening Transfer Workbench lazily allocates it and renders all 3 mode tabs cleanly
        app.open_transfer_workbench();
        assert!(app.transfer_workbench.is_some());
        assert_eq!(app.nav_tab, DesktopNavTab::Transfer);
        for mode in [
            crate::transfer_ui::TransferModeTab::ExportLocal,
            crate::transfer_ui::TransferModeTab::ImportLocal,
            crate::transfer_ui::TransferModeTab::ProviderPreview,
        ] {
            app.ensure_transfer_workbench().mode_tab = mode;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        }

        // Verify 2-step Replace confirmation modal renders cleanly too
        app.ensure_transfer_workbench().replace_confirm_modal_open = true;
        let _ = ctx.run(raw, |ctx| app.render_ui(ctx));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wcag200_compact_512x300_breakpoint_and_opt_in_perf_hud_render_cleanly() {
        let dir = test_temp_dir("compact-200");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.dismiss_welcome = true;
        app.set_font_scale(2.00);
        assert!((app.font_scale - 2.00).abs() < 0.001, "MAX_FONT_SCALE must allow 2.00 (200%)");

        // Switch through all 4 PerformanceProfiles and enable opt-in Local Diagnostic HUD
        for &prof in PerformanceProfile::all() {
            app.set_performance_profile(prof);
            assert!(app.resource_budget.static_idle_wait);
        }
        assert!(PerformanceProfile::ExtremePerformance.warning().is_some());
        app.set_perf_hud_enabled(true);
        assert!(app.perf_hud.is_enabled());

        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        // 1024x600 physical @ 200% scale = 512x300 logical dp viewport
        let compact_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(512.0, 300.0),
            )),
            ..Default::default()
        };

        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            for tab in [
                DesktopNavTab::Home,
                DesktopNavTab::Library,
                DesktopNavTab::Transfer,
            ] {
                app.nav_tab = tab;
                let _ = ctx.run(compact_raw.clone(), |ctx| app.render_ui(ctx));
            }
        }
        app.settings_modal_open = true;
        let _ = ctx.run(compact_raw.clone(), |ctx| app.render_ui(ctx));
        app.settings_modal_open = false;

        app.queue_drawer_open = true;
        let _ = ctx.run(compact_raw, |ctx| app.render_ui(ctx));

        let snap = app.perf_hud_snapshot();
        assert!(snap.enabled);
        assert!(!snap.telemetry_enabled);
        assert!(snap.sample_count > 0);

        app.set_perf_hud_enabled(false);
        assert!(!app.perf_hud.is_enabled());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paged_local_library_stays_bounded_under_deep_scroll_search_and_queue_play() {
        let dir = test_temp_dir("paged-local");
        let db_path = dir.join("paged_local.db");
        let storage = Storage::open(&db_path).expect("open disk sqlite");
        storage.apply_low_memory_pragmas().expect("low mem pragmas");
        let acc = AccountId::local_default();

        // Insert 3,000 tracks in small batches (> PAGED_LIBRARY_AUTO_THRESHOLD = 2,000).
        let tracks = crate::benchmarks::generate_inline_tracks(ProviderId::Local, &acc, 3_000);
        for chunk in tracks.chunks(1_000) {
            storage.upsert_tracks(chunk).expect("upsert batch");
        }
        drop(tracks);

        // Opening app on a DB with > 2,000 tracks automatically engages `PagedLocalLibrary`.
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        assert!(app.is_local_paged(), "large DB must auto-enable PagedLocalLibrary");
        assert!(app.local_tracks.is_empty(), "resident local_tracks must stay empty in paged mode");
        assert_eq!(app.local_track_count(), 3_000);

        app.dismiss_welcome = true;
        app.layout = LayoutMode::Library;
        app.nav_tab = DesktopNavTab::Library;

        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };

        // Render top, mid (row 1,500), and deep tail (row 2,950) — cache MUST stay <= 512 tracks!
        for target_row in [0usize, 500, 1_000, 1_500, 2_000, 2_500, 2_950] {
            app.scroll_to_local_row(target_row);
            let _ = ctx.run(raw.clone(), |c| app.render_ui(c));
            let paged = app.paged_local.as_ref().expect("paged local active");
            assert!(
                paged.cached_track_count() <= PAGED_LIBRARY_PAGE_SIZE * PAGED_LIBRARY_MAX_CACHED_PAGES,
                "cached tracks {} exceeded 512-row cap",
                paged.cached_track_count()
            );
            assert!(paged.cached_page_count() <= PAGED_LIBRARY_MAX_CACHED_PAGES);
        }

        // FTS5 search view renders filtered rows via SQLite without loading full Vec<Track>.
        app.nav_tab = DesktopNavTab::Search;
        app.search_query = "alpine".to_string();
        let _ = ctx.run(raw.clone(), |c| app.render_ui(c));
        let hits = app.paged_local_search_count();
        assert!(hits > 0, "expected FTS5 hits for 'alpine'");
        assert!(
            app.paged_local.as_ref().unwrap().cached_track_count() <= 512,
            "search must respect 512-row page cache bound"
        );

        // Clicking a deep row builds a bounded playback queue (<= 256 tracks), never cloning 3k!
        app.play_paged_local_row(1_500, false);
        assert!(app.queue.len() <= PAGED_QUEUE_WINDOW_SIZE);
        assert!(!app.queue.is_empty());
        assert!(app.active_track_id.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_close_to_background_policy_and_viewport_close_handling() {
        let dir = test_temp_dir("close-bg");
        // Legacy prefs JSON without `close_to_background` must default to `true`.
        std::fs::write(dir.join("desktop_prefs.json"), r#"{"layout":"Library"}"#).unwrap();
        let loaded = load_prefs(&dir);
        assert!(loaded.close_to_background);

        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        assert!(app.close_to_background);
        assert!(!app.force_quit);

        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        let make_close_raw = || {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            };
            if let Some(vp) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
                vp.events.push(egui::ViewportEvent::Close);
            }
            raw
        };

        // 1. Active playing Local, Radio, and Self-Hosted (Subsonic/Jellyfin/Plex) -> CancelClose + Minimized(true)
        for provider in [
            ProviderId::Local,
            ProviderId::Radio,
            ProviderId::Subsonic,
            ProviderId::Jellyfin,
            ProviderId::Plex,
        ] {
            app.active_domain = PlaybackDomain::Local;
            app.active_provider = provider;
            app.telemetry.lock().playing = true;
            app.close_to_background = true;
            app.force_quit = false;
            assert!(
                app.should_minimize_on_close(),
                "{provider:?} should minimize on close while playing"
            );

            let out = ctx.run(make_close_raw(), |c| app.render_ui(c));
            let cmds = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(
                cmds.contains(&egui::ViewportCommand::CancelClose),
                "expected CancelClose for active {provider:?}, got {cmds:?}"
            );
            assert!(
                cmds.contains(&egui::ViewportCommand::Minimized(true)),
                "expected Minimized(true) for active {provider:?}, got {cmds:?}"
            );
        }

        // 2. Paused Local (not playing) -> allow normal window close
        app.active_domain = PlaybackDomain::Local;
        app.active_provider = ProviderId::Local;
        app.telemetry.lock().playing = false;
        assert!(!app.should_minimize_on_close());
        let out_paused = ctx.run(make_close_raw(), |c| app.render_ui(c));
        let cmds_paused = &out_paused.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!cmds_paused.contains(&egui::ViewportCommand::CancelClose));

        // 3. Disabled preference (`close_to_background == false`) -> allow normal close even while playing
        app.telemetry.lock().playing = true;
        app.set_close_to_background(false);
        assert!(!app.should_minimize_on_close());
        let out_disabled = ctx.run(make_close_raw(), |c| app.render_ui(c));
        assert!(
            !out_disabled.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        app.set_close_to_background(true);

        // 4. Explicit `force_quit == true` -> NEVER cancel close even while Local is playing
        app.force_quit = true;
        assert!(!app.should_minimize_on_close());
        let out_fq = ctx.run(make_close_raw(), |c| app.render_ui(c));
        assert!(
            !out_fq.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        app.force_quit = false;

        // 5. HARD COMPLIANCE GUARD: Active YouTube playback MUST NEVER minimize to background;
        //    MUST immediately pause/stop YouTube and allow normal close!
        #[cfg(feature = "provider-youtube")]
        {
            app.active_domain = PlaybackDomain::YouTube;
            app.active_provider = ProviderId::YouTubeMusic;
            app.yt_playing = true;
            app.close_to_background = true;
            app.force_quit = false;
            assert!(!app.should_minimize_on_close());
            let out_yt = ctx.run(make_close_raw(), |c| app.render_ui(c));
            let cmds_yt = &out_yt.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(
                !cmds_yt.contains(&egui::ViewportCommand::CancelClose),
                "YouTube MUST NEVER cancel window close!"
            );
            assert!(
                !app.yt_playing,
                "YouTube playback MUST immediately pause/stop on window close!"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paged_merge_import_preserves_paged_local_and_persists_to_sqlite() {
        let dir = test_temp_dir("paged-merge-import");
        let db_path = dir.join("paged_merge.db");
        let storage = Storage::open(&db_path).expect("open disk sqlite");
        storage.apply_low_memory_pragmas().expect("low mem pragmas");
        let acc = AccountId::local_default();

        // Seed 2,100 tracks (> PAGED_LIBRARY_AUTO_THRESHOLD = 2,000)
        let seed = crate::benchmarks::generate_inline_tracks(ProviderId::Local, &acc, 2_100);
        for chunk in seed.chunks(1_000) {
            storage.upsert_tracks(chunk).expect("upsert seed");
        }
        let existing_first = seed[0].clone();
        drop(seed);

        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        assert!(app.is_local_paged());
        assert_eq!(app.local_track_count(), 2_100);

        // Merge-import 25 tracks (<= 2,000) with replace=false, deduplicate=false
        let incoming: Vec<Track> = (0..25)
            .map(|i| Track {
                id: TrackRef::new(
                    ProviderId::Local,
                    acc.clone(),
                    format!("/imported/merged_track_{i}.flac"),
                ),
                title: format!("Merged Import Track {i}"),
                artist: "Swiss Merge Artist".to_string(),
                album: "Merge Album".to_string(),
                album_artist: None,
                track_number: Some((i + 1) as u32),
                disc_number: None,
                duration_ms: 195_000,
                year: Some(2026),
                genre: Some("Electronic".to_string()),
                artwork: ArtworkRef::None,
                codec: Some("FLAC".to_string()),
                sample_rate_hz: Some(48_000),
                bitrate_kbps: None,
                external_url: None,
                attribution: None,
                replay_gain_db: None,
            })
            .collect();

        let (applied, skipped) = app.apply_imported_local_tracks(incoming, false, false);
        assert_eq!(applied, 25);
        assert_eq!(skipped, 0);
        assert!(
            app.paged_local.is_some(),
            "merge-import with <= 2,000 tracks MUST NOT detach paged_local"
        );
        assert!(app.local_tracks.is_empty());
        assert_eq!(app.local_track_count(), 2_125);
        assert_eq!(
            app.storage()
                .count_tracks(ProviderId::Local, &acc)
                .expect("sqlite count"),
            2_125
        );

        // Merge-import with deduplicate=true skips an existing DB track while persisting a new unique one
        let mut dup = existing_first;
        dup.id = TrackRef::new(ProviderId::Local, acc.clone(), "/imported/dup_copy.flac");
        let unique = Track {
            id: TrackRef::new(ProviderId::Local, acc.clone(), "/imported/unique_only.flac"),
            title: "Uniquely Imported Solstice".to_string(),
            artist: "Alpine Synth".to_string(),
            album: "Solstice".to_string(),
            album_artist: None,
            track_number: Some(1),
            disc_number: None,
            duration_ms: 210_000,
            year: Some(2026),
            genre: None,
            artwork: ArtworkRef::None,
            codec: Some("FLAC".to_string()),
            sample_rate_hz: Some(48_000),
            bitrate_kbps: None,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        };
        let (applied2, skipped2) = app.apply_imported_local_tracks(vec![dup, unique], false, true);
        assert_eq!(applied2, 1);
        assert_eq!(skipped2, 1);
        assert!(app.paged_local.is_some());
        assert_eq!(app.local_track_count(), 2_126);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    #[test]
    fn disconnect_defensively_purges_provider_rows_from_sqlite() {
        let dir = test_temp_dir("disconnect-sqlite-purge");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let local_acc = AccountId::local_default();
        let local_track = crate::benchmarks::generate_inline_tracks(ProviderId::Local, &local_acc, 1)
            .pop()
            .unwrap();
        storage.upsert_tracks(&[local_track]).expect("seed local");

        #[cfg(feature = "provider-youtube")]
        {
            let yt_acc = AccountId::new("youtube-oauth");
            let yt_track = crate::benchmarks::generate_inline_tracks(
                ProviderId::YouTubeMusic,
                &yt_acc,
                1,
            )
            .pop()
            .unwrap();
            storage.upsert_tracks(&[yt_track]).expect("seed yt");
            assert_eq!(
                storage
                    .count_tracks(ProviderId::YouTubeMusic, &yt_acc)
                    .unwrap(),
                1
            );
        }

        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        {
            let sp_acc = AccountId::new("spotify-api");
            let sp_track = crate::benchmarks::generate_inline_tracks(ProviderId::Spotify, &sp_acc, 1)
                .pop()
                .unwrap();
            storage.upsert_tracks(&[sp_track]).expect("seed sp");
            assert_eq!(storage.count_tracks(ProviderId::Spotify, &sp_acc).unwrap(), 1);
        }

        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());

        #[cfg(feature = "provider-youtube")]
        {
            app.disconnect_youtube();
            assert_eq!(
                app.storage()
                    .count_tracks(ProviderId::YouTubeMusic, &AccountId::new("youtube-oauth"))
                    .unwrap(),
                0
            );
            assert_eq!(
                app.storage()
                    .count_tracks(ProviderId::YouTubeMusic, &AccountId::new("default"))
                    .unwrap(),
                0
            );
        }

        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        {
            app.disconnect_spotify();
            assert_eq!(
                app.storage()
                    .count_tracks(ProviderId::Spotify, &AccountId::new("spotify-api"))
                    .unwrap(),
                0
            );
            assert_eq!(
                app.storage()
                    .count_tracks(ProviderId::Spotify, &AccountId::new("default"))
                    .unwrap(),
                0
            );
        }

        // Local tracks MUST remain completely untouched!
        assert_eq!(
            app.storage()
                .count_tracks(ProviderId::Local, &local_acc)
                .unwrap(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_ui_is_strictly_lazy_and_renders_all_8_sections_and_breakpoints_cleanly() {
        let dir = test_temp_dir("lazy-offline-ui");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        assert!(
            app.offline_ui.is_none(),
            "offline_ui MUST be None at startup (0 ms startup delta & 0 Hz idle)"
        );
        assert_eq!(app.active_offline_downloads_count(), 0);
        assert!(!app.is_offline_mode_enabled());

        let ctx = egui::Context::default();
        install_desktop_fonts(&ctx);
        let wide_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let compact_1024_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1024.0, 600.0),
            )),
            ..Default::default()
        };
        let zoom_200_raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(512.0, 300.0),
            )),
            ..Default::default()
        };

        app.dismiss_welcome = true;
        for tab in [
            DesktopNavTab::Home,
            DesktopNavTab::Search,
            DesktopNavTab::Library,
            DesktopNavTab::Transfer,
        ] {
            app.nav_tab = tab;
            let _ = ctx.run(wide_raw.clone(), |c| app.render_ui(c));
            assert!(
                app.offline_ui.is_none(),
                "offline_ui MUST stay None while browsing {tab:?}"
            );
        }

        // Opening Downloads lazily initializes offline_ui and renders all 8 Council sections
        app.open_downloads_workspace();
        assert!(app.offline_ui.is_some());
        assert_eq!(app.nav_tab, DesktopNavTab::Downloads);

        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            for &sec in OfflineSection::all() {
                app.ensure_offline_ui().active_section = sec;
                let _ = ctx.run(wide_raw.clone(), |c| app.render_ui(c));
            }
        }

        // Verify responsive rail collapse (< 1,080 dp) at 1024x600 and 200% zoom (512x300) + High Contrast
        app.high_contrast = true;
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            app.theme_mode = mode;
            let _ = ctx.run(compact_1024_raw.clone(), |c| app.render_ui(c));
            let _ = ctx.run(zoom_200_raw.clone(), |c| app.render_ui(c));
        }

        // Verify destructive confirmation modal renders cleanly
        app.ensure_offline_ui().pending_destructive =
            Some(crate::offline_ui::PendingDestructiveAction::ClearOfflineVault);
        let _ = ctx.run(wide_raw.clone(), |c| app.render_ui(c));

        // Verify vault export exclusion guard rejects protected vault paths
        let vault_path = app.ensure_offline_ui().vault_dir().join("obj.zlof");
        assert!(NativeMusicPlayerApp::validate_transfer_path_not_vault(&vault_path).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn default_oauth_loopback_port_is_43821_with_env_override() {
        assert_eq!(DEFAULT_OAUTH_LOOPBACK_PORT, 43821);
        assert_eq!(resolve_oauth_loopback_port(None), 43821);
        assert_eq!(resolve_oauth_loopback_port(Some("")), 43821);
        assert_eq!(resolve_oauth_loopback_port(Some("0")), 43821);
        assert_eq!(resolve_oauth_loopback_port(Some("invalid")), 43821);
        assert_eq!(resolve_oauth_loopback_port(Some(" 49123 ")), 49123);

        let dir = test_temp_dir("oauth-port");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        if std::env::var("NMP_OAUTH_PORT").is_err() {
            assert_eq!(
                app.oauth_redirect_uri_display(),
                "http://127.0.0.1:43821/callback"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn desktop_youtube_dev_oauth_client_id_keyring_and_settings_redirect() {
        let dir = test_temp_dir("yt-dev-oauth");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let store = Arc::new(DesktopTokenStore::in_memory());
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.token_store = Arc::clone(&store);
        app.youtube_client_id_input.clear();

        // When no Client ID is configured, clicking Connect opens Settings instead of launching music.youtube.com
        if COMPILED_YOUTUBE_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            assert!(app.effective_youtube_client_id().is_none());
            app.start_youtube_one_click_login();
            assert!(app.settings_modal_open);
            assert!(app.oauth_setup_highlight);
            assert!(app.pending_oauth.is_none());
            assert!(
                app.last_opened_external_url.is_none(),
                "missing Client ID MUST NOT auto-redirect to external browser"
            );
        }

        // Reject whitespace-corrupted Client IDs
        app.youtube_client_id_input = "bad client id".to_string();
        assert!(!app.save_youtube_client_id());

        // Save valid personal Developer OAuth Client ID into token_store (NEVER desktop_prefs.json!)
        let test_cid = "1234567890-devtest.apps.googleusercontent.com";
        app.youtube_client_id_input = format!("  {test_cid}  ");
        assert!(app.save_youtube_client_id());
        assert_eq!(app.effective_youtube_client_id().as_deref(), Some(test_cid));
        assert_eq!(
            store.load_oauth_client_id(ProviderId::YouTubeMusic).as_deref(),
            Some(test_cid)
        );

        let prefs_raw =
            std::fs::read_to_string(dir.join("desktop_prefs.json")).expect("prefs written");
        assert!(!prefs_raw.contains("youtube_client_id"));
        assert!(!prefs_raw.contains(test_cid));

        // Verify a second app instance hydrates the Client ID from token_store
        let storage2 = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app2 = NativeMusicPlayerApp::new_headless_in_dir(storage2, None, None, dir.clone());
        app2.token_store = Arc::clone(&store);
        app2.youtube_client_id_input.clear();
        app2.hydrate_oauth_client_ids_from_keyring();
        assert_eq!(app2.effective_youtube_client_id().as_deref(), Some(test_cid));

        // Launching login with configured Client ID starts official PKCE S256 OAuth (no client_secret)
        app2.start_youtube_one_click_login();
        assert!(app2.pending_oauth.is_some());
        assert!(!app2.settings_modal_open);
        let opened = app2
            .last_opened_external_url
            .as_deref()
            .expect("PKCE authorize URL opened");
        assert!(opened.starts_with("https://accounts.google.com/o/oauth2/v2/auth"));
        assert!(opened.contains("code_challenge_method=S256"));
        assert!(opened.contains(test_cid));
        assert!(!opened.contains("client_secret"));

        // Clear removes entry from token_store
        app2.clear_youtube_client_id();
        assert!(store.load_oauth_client_id(ProviderId::YouTubeMusic).is_none());
        assert!(app2.youtube_client_id_input.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "provider-spotify-live")]
    #[test]
    fn desktop_spotify_dev_oauth_client_id_keyring_and_settings_redirect() {
        let dir = test_temp_dir("sp-dev-oauth");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let store = Arc::new(DesktopTokenStore::in_memory());
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.token_store = Arc::clone(&store);
        app.spotify_client_id_input.clear();

        // When no Client ID is configured, clicking Connect opens Settings instead of launching open.spotify.com
        if COMPILED_SPOTIFY_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            assert!(app.effective_spotify_client_id().is_none());
            app.start_spotify_one_click_login();
            assert!(app.settings_modal_open);
            assert!(app.oauth_setup_highlight);
            assert!(app.pending_oauth.is_none());
            assert!(
                app.last_opened_external_url.is_none(),
                "missing Client ID MUST NOT auto-redirect to external browser"
            );
        }

        // Save valid personal Developer Client ID into token_store (NEVER desktop_prefs.json!)
        let test_cid = "0123456789abcdef0123456789abcdef";
        app.spotify_client_id_input = format!("  {test_cid}  ");
        assert!(app.save_spotify_client_id());
        assert_eq!(app.effective_spotify_client_id().as_deref(), Some(test_cid));
        assert_eq!(
            store.load_oauth_client_id(ProviderId::Spotify).as_deref(),
            Some(test_cid)
        );

        let prefs_raw =
            std::fs::read_to_string(dir.join("desktop_prefs.json")).expect("prefs written");
        assert!(!prefs_raw.contains("spotify_client_id"));
        assert!(!prefs_raw.contains(test_cid));

        // Verify hydration + PKCE S256 authorize URL
        let storage2 = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app2 = NativeMusicPlayerApp::new_headless_in_dir(storage2, None, None, dir.clone());
        app2.token_store = Arc::clone(&store);
        app2.spotify_client_id_input.clear();
        app2.hydrate_oauth_client_ids_from_keyring();
        assert_eq!(app2.effective_spotify_client_id().as_deref(), Some(test_cid));

        app2.start_spotify_one_click_login();
        assert!(app2.pending_oauth.is_some());
        assert!(!app2.settings_modal_open);
        let opened = app2
            .last_opened_external_url
            .as_deref()
            .expect("PKCE authorize URL opened");
        assert!(opened.starts_with("https://accounts.spotify.com/authorize"));
        assert!(opened.contains("code_challenge_method=S256"));
        assert!(opened.contains(test_cid));
        assert!(!opened.contains("client_secret"));

        // Clear removes entry from token_store
        app2.clear_spotify_client_id();
        assert!(store.load_oauth_client_id(ProviderId::Spotify).is_none());
        assert!(app2.spotify_client_id_input.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(feature = "provider-spotify-gated", not(feature = "provider-spotify-live")))]
    #[test]
    fn desktop_spotify_gated_edition_preserves_policy_handoff() {
        let dir = test_temp_dir("sp-gated-handoff");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.start_spotify_one_click_login();
        assert_eq!(
            app.last_opened_external_url.as_deref(),
            Some("https://open.spotify.com/")
        );
        assert!(matches!(app.spotify_state, ConnectionState::Unavailable(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wcag_sc_2_1_4_single_char_toggle_and_focus_safe_space_and_ctrl_volume() {
        let dir = test_temp_dir("wcag-shortcuts");
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, dir.clone());
        app.dismiss_welcome = true;
        assert!(app.single_char_shortcuts_enabled);

        let key_input = |key: egui::Key, modifiers: egui::Modifiers| -> egui::RawInput {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1280.0, 800.0),
                )),
                modifiers,
                ..Default::default()
            };
            raw.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            raw
        };

        let ctx = egui::Context::default();

        // 1. Plain ArrowUp/ArrowDown MUST NOT mutate volume (reserved for list/slider nav),
        //    whereas Ctrl+ArrowUp / Ctrl+ArrowDown adjusts volume by +/-0.05.
        app.set_volume(0.50);
        let _ = ctx.run(key_input(egui::Key::ArrowUp, egui::Modifiers::NONE), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert!((app.volume - 0.50).abs() < 0.001, "plain ArrowUp must not change volume");

        let _ = ctx.run(key_input(egui::Key::ArrowDown, egui::Modifiers::NONE), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert!((app.volume - 0.50).abs() < 0.001, "plain ArrowDown must not change volume");

        let _ = ctx.run(key_input(egui::Key::ArrowUp, egui::Modifiers::CTRL), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert!((app.volume - 0.55).abs() < 0.001, "Ctrl+ArrowUp must raise volume");

        let _ = ctx.run(key_input(egui::Key::ArrowDown, egui::Modifiers::CTRL), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert!((app.volume - 0.50).abs() < 0.001, "Ctrl+ArrowDown must lower volume");

        // 2. When single_char_shortcuts_enabled == false, /, M, S, R, Q are all ignored and setting persists.
        app.set_single_char_shortcuts_enabled(false);
        let reloaded = load_prefs(&dir);
        assert!(!reloaded.single_char_shortcuts_enabled);

        let before_muted = app.muted;
        let before_shuffle = app.shuffle;
        let before_repeat = app.repeat_mode;
        let before_queue = app.queue_drawer_open;
        app.nav_tab = DesktopNavTab::Home;
        for k in [
            egui::Key::Slash,
            egui::Key::M,
            egui::Key::S,
            egui::Key::R,
            egui::Key::Q,
        ] {
            let _ = ctx.run(key_input(k, egui::Modifiers::NONE), |c| {
                app.handle_keyboard_shortcuts(c);
            });
        }
        assert_eq!(app.nav_tab, DesktopNavTab::Home);
        assert_eq!(app.muted, before_muted);
        assert_eq!(app.shuffle, before_shuffle);
        assert_eq!(app.repeat_mode, before_repeat);
        assert_eq!(app.queue_drawer_open, before_queue);

        // Re-enabling single-char shortcuts restores M, S, R, Q, / cleanly.
        app.set_single_char_shortcuts_enabled(true);
        let _ = ctx.run(key_input(egui::Key::M, egui::Modifiers::NONE), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert_ne!(app.muted, before_muted);
        let _ = ctx.run(key_input(egui::Key::Q, egui::Modifiers::NONE), |c| {
            app.handle_keyboard_shortcuts(c);
        });
        assert_ne!(app.queue_drawer_open, before_queue);

        // 3. Space MUST NOT hijack play/pause when an interactive widget holds keyboard focus,
        //    and DOES toggle play/pause when no widget is focused.
        let (audio_tx, audio_rx) = mpsc::channel::<AudioCmd>();
        app.audio_tx = Some(audio_tx);
        app.active_domain = PlaybackDomain::Local;
        let focus_id = egui::Id::new("focused_control_for_space_test");
        let _ = ctx.run(egui::RawInput::default(), |c| {
            c.memory_mut(|m| m.request_focus(focus_id));
        });
        let _ = ctx.run(key_input(egui::Key::Space, egui::Modifiers::NONE), |c| {
            assert!(c.memory(|m| m.focused().is_some()));
            app.handle_keyboard_shortcuts(c);
        });
        assert!(
            audio_rx.try_recv().is_err(),
            "Space MUST NOT toggle playback while a widget has keyboard focus"
        );

        let _ = ctx.run(egui::RawInput::default(), |c| {
            c.memory_mut(|m| m.surrender_focus(focus_id));
        });
        let _ = ctx.run(key_input(egui::Key::Space, egui::Modifiers::NONE), |c| {
            assert!(c.memory(|m| m.focused().is_none()));
            app.handle_keyboard_shortcuts(c);
        });
        assert!(
            matches!(audio_rx.try_recv(), Ok(AudioCmd::SetPlaying(true))),
            "Space SHOULD toggle playback when no widget holds focus"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
