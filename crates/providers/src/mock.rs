//! Deterministic zero-network [`SyntheticProvider`] for reproducible 1k/10k/100k track
//! benchmarks (Section 3.3) and stress-testing UI/search/pagination without external APIs.
//!
//! All generated metadata is 100% synthetic, MIT-licensed, and deterministic across
//! architectures via SplitMix64 + FNV-1a seeding. Search is accelerated by an inverted
//! token index backed by a contiguous pre-lowercased byte arena for sub-millisecond
//! lookups across 100,000 tracks.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use nmp_core::{
    AccountId, AccountStatus, Album, Artist, ArtworkRef, CapabilitySet, PlaybackBackend,
    PlaybackSource, Playlist, PolicyGate, ProviderId, Track, TrackRef,
};

use crate::traits::{MusicProvider, Page, PageRequest, ProviderError, SearchResult};

/// Deterministic fixture preset: 1,000 tracks.
pub const PRESET_1K: usize = 1_000;
/// Deterministic fixture preset: 10,000 tracks.
pub const PRESET_10K: usize = 10_000;
/// Deterministic fixture preset: 100,000 tracks.
pub const PRESET_100K: usize = 100_000;

/// Default deterministic seed for [`SyntheticProvider`] fixture generation.
pub const DEFAULT_SYNTHETIC_SEED: u64 = 0x5A45_524F_4C4F_4731;

/// Maximum page size accepted by [`SyntheticProvider`] paginated endpoints.
const MAX_PAGE_LIMIT: u32 = 1_000;

/// Maximum unique albums or artists materialized per search call.
const MAX_SEARCH_ENTITY_SUMMARY: usize = 100;

/// Maximum inverted vocabulary cardinality scanned for substring candidate lookup before
/// falling back to the contiguous haystack byte arena scan.
const MAX_INDEXED_VOCAB_SCAN: usize = 8_192;

const ARTIST_ADJECTIVES: &[&str] = &[
    "Alpine", "Amber", "Arctic", "Autumn", "Boreal", "Cedar", "Cobalt", "Copper", "Coral",
    "Crimson", "Crystal", "Distant", "Drift", "Dusk", "Echo", "Emerald", "Fjord", "Glass",
    "Golden", "Granite", "Harbor", "Horizon", "Indigo", "Ivory", "Jade", "Lantern", "Lunar",
    "Meadow", "Midnight", "Misty", "Nordic", "Obsidian", "Ochre", "Opal", "Pebble", "Pine",
    "Polar", "Quartz", "Quiet", "River", "Saffron", "Silver", "Slate", "Solar", "Still", "Summit",
    "Timber", "Velvet", "Verdant", "Winter",
];

const ARTIST_NOUNS: &[&str] = &[
    "Acoustics", "Archive", "Atlas", "Beacon", "Cadence", "Chamber", "Chorus", "Circuit",
    "Collective", "Compass", "Consort", "Current", "Ensemble", "Field", "Foundry", "Frequency",
    "Garden", "Harmonics", "Hollow", "Index", "Instruments", "Interval", "Kinetic", "Loom",
    "Machine", "Meridian", "Motif", "Network", "Nocturne", "Observatory", "Octet", "Orchard",
    "Orchestra", "Oscillator", "Passage", "Pavilion", "Pendulum", "Pulse", "Quartet", "Resonance",
    "Ridge", "Signal", "Sinfonia", "Sketchbook", "Sonics", "Studio", "Synthesis", "Telemetry",
    "Terrace", "Workshop",
];

const ALBUM_PREFIXES: &[&str] = &[
    "Acoustic", "Analog", "Ambient", "Chamber", "Chromatic", "Coastal", "Collected", "Daybreak",
    "Digital", "Evening", "Field", "Floating", "Harmonic", "Highland", "Kinetic", "Late",
    "Linear", "Lowland", "Magnetic", "Minimal", "Modern", "Modular", "Morning", "Nocturnal",
    "Northern", "Open", "Parallel", "Pastoral", "Quiet", "Resonant", "Seasonal", "Silent",
    "Southern", "Spectral", "Static", "Subtle", "Thermal", "Tidal", "Transit", "Winter",
];

const ALBUM_NOUNS: &[&str] = &[
    "Sketches", "Studies", "Transmissions", "Landscapes", "Intervals", "Sessions", "Tapes",
    "Etudes", "Diagrams", "Postcards", "Fragments", "Variations", "Chronicles", "Sequences",
    "Impressions", "Blueprints", "Catalog", "Preludes", "Suites", "Reflections", "Notebooks",
    "Echoes", "Horizons", "Contours", "Textures", "Signals", "Passages", "Monographs", "Overtures",
    "Archives",
];

const TITLE_FIRST: &[&str] = &[
    "A", "After", "Along", "Beneath", "Between", "Beyond", "Blue", "Bright", "Calm", "Clear",
    "Cold", "Copper", "Dark", "Deep", "Distant", "Early", "Empty", "Fading", "Far", "First",
    "Floating", "Gentle", "Glass", "Glowing", "Gray", "Green", "Half", "Hidden", "High", "Hollow",
    "Inner", "Last", "Light", "Long", "Low", "Mist", "Near", "Night", "North", "Open", "Outer",
    "Pale", "Paper", "Quiet", "Rain", "Rising", "Second", "Shifting", "Short", "Silver", "Slow",
    "Small", "Soft", "South", "Spring", "Still", "Stone", "Summer", "Third", "Warm", "West",
    "White", "Wide", "Wild",
];

const TITLE_SECOND: &[&str] = &[
    "Air", "Alley", "Arc", "Avenue", "Bay", "Bell", "Bridge", "Brook", "Canyon", "Chord", "Cloud",
    "Coast", "Corridor", "Cove", "Creek", "Crossing", "Current", "Dawn", "Delta", "Drift", "Dune",
    "Echo", "Edge", "Field", "Flame", "Floor", "Forest", "Frame", "Frost", "Gate", "Glade", "Glow",
    "Grove", "Hall", "Harbor", "Haze", "Hill", "Hour", "Island", "Key", "Lake", "Lane", "Leaf",
    "Line", "Loop", "Marsh", "Meadow", "Mirror", "Mist", "Moon", "Note", "Orbit", "Path", "Peak",
    "Phase", "Pier", "Pine", "Plain", "Pond", "Port", "Pulse", "Rain", "Range", "Reef", "Ridge",
    "Ring", "River", "Road", "Room", "Sea", "Shade", "Shore", "Signal", "Sky", "Snow", "Sound",
    "Spark", "Spire", "Star", "Step", "Stream", "Street", "Sun", "Swell", "Tide", "Tone", "Tower",
    "Track", "Trail", "Tree", "Vale", "Valley", "View", "Voice", "Walk", "Wall", "Water", "Wave",
    "Wind", "Window",
];

const GENRES: &[&str] = &[
    "Ambient",
    "Electronic",
    "Classical",
    "Jazz",
    "Synthwave",
    "Acoustic",
    "Indie Rock",
    "Post-Rock",
    "Chamber",
    "Lo-Fi",
    "Orchestral",
    "Minimal",
];

const PLAYLIST_TEMPLATES: &[(&str, &str)] = &[
    ("Focus Acoustics", "Calm instrumental tracks for deep work."),
    (
        "Late Night Synth",
        "Warm electronic textures for evening listening.",
    ),
    (
        "High-Res Showcase",
        "Lossless FLAC and WAV tracks at 48-96 kHz.",
    ),
    (
        "Morning Tempo",
        "Upbeat synthetic selections to start the day.",
    ),
    (
        "Chamber & Classical",
        "Acoustic chamber and orchestral studies.",
    ),
    (
        "Deep Listening",
        "Longer-form atmospheric and ambient pieces.",
    ),
    (
        "Studio Reference Mix",
        "Balanced multi-codec playback verification set.",
    ),
    ("Commute Rotation", "Compact everyday listening mix."),
];

/// Deterministic, architecture-independent SplitMix64 PRNG.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    fn gen_range_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() % (upper as u64)) as usize
    }

    #[inline]
    fn gen_range_u32(&mut self, lo: u32, hi_inclusive: u32) -> u32 {
        let span = u64::from(hi_inclusive.saturating_sub(lo)) + 1;
        lo + (self.next_u64() % span) as u32
    }

    #[inline]
    fn gen_range_u64(&mut self, lo: u64, hi_inclusive: u64) -> u64 {
        let span = hi_inclusive.saturating_sub(lo).saturating_add(1);
        lo + (self.next_u64() % span)
    }

    #[inline]
    fn gen_range_i32(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        let span = (i64::from(hi_inclusive) - i64::from(lo) + 1) as u64;
        (i64::from(lo) + (self.next_u64() % span) as i64) as i32
    }
}

fn derive_seed(base_seed: u64, salt: &str, provider: ProviderId, account: &AccountId) -> u64 {
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = base_seed ^ 0xcbf2_9ce4_8422_2325;
    for byte in salt
        .bytes()
        .chain([0xffu8])
        .chain(provider.as_str().bytes())
        .chain([0xfeu8])
        .chain(account.as_str().bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Deterministic zero-network [`MusicProvider`] with 1k/10k/100k track fixtures and
/// fast indexed search for Section 3.3 benchmarks.
pub struct SyntheticProvider {
    provider_id: ProviderId,
    account_id: AccountId,
    tracks: Vec<Track>,
    playlists: Vec<Playlist>,
    /// Contiguous UTF-8 arena storing pre-lowercased `"title\x1fartist\x1falbum"` haystacks.
    haystack_buf: String,
    /// Byte offsets into `haystack_buf` (length = `tracks.len() + 1`).
    haystack_offsets: Vec<usize>,
    /// Inverted index mapping lowercased alphanumeric word tokens to sorted track indices.
    token_index: HashMap<String, Vec<u32>>,
    /// Maps `track.id.opaque_id` -> index in `tracks`.
    track_index: HashMap<String, usize>,
}

impl std::fmt::Debug for SyntheticProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyntheticProvider")
            .field("provider_id", &self.provider_id)
            .field("account_id", &self.account_id)
            .field("track_count", &self.tracks.len())
            .field("playlist_count", &self.playlists.len())
            .field("indexed_tokens", &self.token_index.len())
            .finish()
    }
}

impl SyntheticProvider {
    /// Creates a deterministic [`SyntheticProvider`] containing `track_count` tracks
    /// under `ProviderId::Local` / `"synthetic-bench"`.
    pub fn new(track_count: usize) -> Self {
        Self::with_config(
            ProviderId::Local,
            AccountId::new("synthetic-bench"),
            track_count,
            DEFAULT_SYNTHETIC_SEED,
        )
    }

    /// Creates the deterministic 1,000-track benchmark preset.
    pub fn preset_1k() -> Self {
        Self::new(PRESET_1K)
    }

    /// Creates the deterministic 10,000-track benchmark preset.
    pub fn preset_10k() -> Self {
        Self::new(PRESET_10K)
    }

    /// Creates the deterministic 100,000-track benchmark preset.
    pub fn preset_100k() -> Self {
        Self::new(PRESET_100K)
    }

    /// Creates a deterministic [`SyntheticProvider`] with explicit provider scope,
    /// account scope, track count, and PRNG seed.
    pub fn with_config(
        provider: ProviderId,
        account: AccountId,
        track_count: usize,
        seed: u64,
    ) -> Self {
        let tracks = Self::generate_tracks(provider, &account, track_count, seed);
        let playlists = Self::generate_playlists(provider, &account, &tracks, seed);
        Self::from_tracks(provider, account, tracks, playlists)
    }

    /// Builds a [`SyntheticProvider`] index from pre-constructed tracks and playlists.
    pub fn from_tracks(
        provider_id: ProviderId,
        account_id: AccountId,
        tracks: Vec<Track>,
        playlists: Vec<Playlist>,
    ) -> Self {
        let count = tracks.len();
        let mut haystack_buf = String::with_capacity(count.saturating_mul(64));
        let mut haystack_offsets = Vec::with_capacity(count.saturating_add(1));
        let mut token_index: HashMap<String, Vec<u32>> = HashMap::with_capacity(512);
        let mut track_index = HashMap::with_capacity(count);

        haystack_offsets.push(0);
        for (idx, track) in tracks.iter().enumerate() {
            push_lowercased(&mut haystack_buf, &track.title);
            haystack_buf.push('\x1f');
            push_lowercased(&mut haystack_buf, &track.artist);
            haystack_buf.push('\x1f');
            push_lowercased(&mut haystack_buf, &track.album);
            haystack_offsets.push(haystack_buf.len());
            track_index.insert(track.id.opaque_id.clone(), idx);
        }

        let mut track_tokens: Vec<&str> = Vec::with_capacity(16);
        for idx in 0..count {
            if let Ok(idx_u32) = u32::try_from(idx) {
                let slice = &haystack_buf[haystack_offsets[idx]..haystack_offsets[idx + 1]];
                track_tokens.clear();
                collect_alnum_tokens(slice, &mut track_tokens);
                track_tokens.sort_unstable();
                track_tokens.dedup();
                for token in &track_tokens {
                    if let Some(list) = token_index.get_mut(*token) {
                        list.push(idx_u32);
                    } else {
                        token_index.insert((*token).to_owned(), vec![idx_u32]);
                    }
                }
            }
        }

        Self {
            provider_id,
            account_id,
            tracks,
            playlists,
            haystack_buf,
            haystack_offsets,
            token_index,
            track_index,
        }
    }

    /// Returns the total number of tracks hosted by this provider.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Returns the total number of playlists hosted by this provider.
    pub fn playlist_count(&self) -> usize {
        self.playlists.len()
    }

    /// Returns a read-only slice of all generated tracks.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Deterministically generates `count` synthetic [`Track`] items without any I/O or network.
    pub fn generate_tracks(
        provider: ProviderId,
        account: &AccountId,
        count: usize,
        seed: u64,
    ) -> Vec<Track> {
        let mut rng = SplitMix64::new(derive_seed(seed, "synthetic-tracks-v1", provider, account));
        let mut tracks = Vec::with_capacity(count);

        let mut current_album_remaining: u32 = 0;
        let mut current_artist = String::new();
        let mut current_album = String::new();
        let mut current_year: u32 = 2020;
        let mut current_genre: &'static str = GENRES[0];
        let mut current_track_in_album: u32 = 0;
        let mut current_disc: u32 = 1;
        let mut album_counter: usize = 0;

        for idx in 0..count {
            if current_album_remaining == 0 {
                let adj = ARTIST_ADJECTIVES[rng.gen_range_usize(ARTIST_ADJECTIVES.len())];
                let noun = ARTIST_NOUNS[rng.gen_range_usize(ARTIST_NOUNS.len())];
                current_artist = format!("{adj} {noun}");

                let album_prefix = ALBUM_PREFIXES[rng.gen_range_usize(ALBUM_PREFIXES.len())];
                let album_noun = ALBUM_NOUNS[rng.gen_range_usize(ALBUM_NOUNS.len())];
                album_counter += 1;
                current_album = format!(
                    "{album_prefix} {album_noun} Vol. {}",
                    (album_counter % 12) + 1
                );

                current_year = rng.gen_range_u32(1975, 2025);
                current_genre = GENRES[rng.gen_range_usize(GENRES.len())];
                current_album_remaining = rng.gen_range_u32(8, 14);
                current_track_in_album = 0;
                current_disc = if current_album_remaining > 12 {
                    rng.gen_range_u32(1, 2)
                } else {
                    1
                };
            }

            current_track_in_album += 1;
            current_album_remaining -= 1;

            let t1 = TITLE_FIRST[rng.gen_range_usize(TITLE_FIRST.len())];
            let t2 = TITLE_SECOND[rng.gen_range_usize(TITLE_SECOND.len())];
            let title = if idx % 7 == 0 {
                format!("{t1} {t2} (Part {})", (idx % 4) + 1)
            } else {
                format!("{t1} {t2}")
            };

            let (codec, sample_rate_hz, bitrate_kbps) = match rng.gen_range_usize(4) {
                0 => {
                    let sr = match rng.gen_range_usize(3) {
                        0 => 44_100,
                        1 => 48_000,
                        _ => 96_000,
                    };
                    let br = if sr == 96_000 { 2_400 } else { 980 };
                    ("FLAC", sr, br)
                }
                1 => {
                    let sr = if rng.gen_range_usize(10) < 7 {
                        44_100
                    } else {
                        48_000
                    };
                    let br = match rng.gen_range_usize(3) {
                        0 => 192,
                        1 => 256,
                        _ => 320,
                    };
                    ("MP3", sr, br)
                }
                2 => {
                    let br = match rng.gen_range_usize(3) {
                        0 => 128,
                        1 => 160,
                        _ => 192,
                    };
                    ("Opus", 48_000, br)
                }
                _ => {
                    let sr = match rng.gen_range_usize(3) {
                        0 => 44_100,
                        1 => 48_000,
                        _ => 96_000,
                    };
                    let br = match sr {
                        44_100 => 1_411,
                        48_000 => 1_536,
                        _ => 3_072,
                    };
                    ("WAV", sr, br)
                }
            };

            let duration_ms = rng.gen_range_u64(90_000, 420_000);
            let replay_gain_db = if idx % 5 == 0 {
                None
            } else {
                Some(rng.gen_range_i32(-8, 4))
            };

            let opaque_id = format!(
                "synth-{}-{}-{:06}",
                provider.as_str(),
                account.as_str(),
                idx
            );

            tracks.push(Track {
                id: TrackRef {
                    provider,
                    account_scope: account.clone(),
                    opaque_id,
                },
                title,
                artist: current_artist.clone(),
                album: current_album.clone(),
                album_artist: Some(current_artist.clone()),
                track_number: Some(current_track_in_album),
                disc_number: Some(current_disc),
                duration_ms,
                year: Some(current_year),
                genre: Some(current_genre.to_string()),
                artwork: ArtworkRef::None,
                codec: Some(codec.to_string()),
                sample_rate_hz: Some(sample_rate_hz),
                bitrate_kbps: Some(bitrate_kbps),
                external_url: None,
                attribution: None,
                replay_gain_db,
            });
        }

        tracks
    }

    /// Deterministically generates themed [`Playlist`] fixtures from `tracks`.
    pub fn generate_playlists(
        provider: ProviderId,
        account: &AccountId,
        tracks: &[Track],
        seed: u64,
    ) -> Vec<Playlist> {
        if tracks.is_empty() {
            return Vec::new();
        }

        let mut rng =
            SplitMix64::new(derive_seed(seed, "synthetic-playlists-v1", provider, account));
        let mut playlists = Vec::with_capacity(PLAYLIST_TEMPLATES.len());

        for (pl_idx, (name, description)) in PLAYLIST_TEMPLATES.iter().enumerate() {
            let max_size = tracks.len().min(50);
            let min_size = tracks.len().clamp(1, 5);
            let target_len = if min_size >= max_size {
                max_size
            } else {
                rng.gen_range_u32(min_size as u32, max_size as u32) as usize
            };

            let mut selected = Vec::with_capacity(target_len);
            if pl_idx == 2 {
                for track in tracks {
                    if selected.len() >= target_len {
                        break;
                    }
                    if matches!(track.codec.as_deref(), Some("FLAC") | Some("WAV")) {
                        selected.push(track.clone());
                    }
                }
            }

            if selected.is_empty() {
                let start = rng.gen_range_usize(tracks.len());
                let step = coprime_step((pl_idx + 1).max(1), tracks.len());
                let mut cursor = start;
                let mut visited = 0usize;
                while selected.len() < target_len && visited < tracks.len() {
                    selected.push(tracks[cursor].clone());
                    cursor = (cursor + step) % tracks.len();
                    visited += 1;
                }
            }

            playlists.push(Playlist {
                id: TrackRef {
                    provider,
                    account_scope: account.clone(),
                    opaque_id: format!(
                        "synth-{}-{}-playlist-{:03}",
                        provider.as_str(),
                        account.as_str(),
                        pl_idx
                    ),
                },
                name: (*name).to_string(),
                description: Some((*description).to_string()),
                owner: Some(account.as_str().to_string()),
                track_count: selected.len() as u32,
                tracks: selected,
                editable: true,
            });
        }

        playlists
    }

    #[inline]
    fn haystack(&self, idx: usize) -> &str {
        let start = self.haystack_offsets[idx];
        let end = self.haystack_offsets[idx + 1];
        &self.haystack_buf[start..end]
    }

    /// Computes a sorted superset of candidate track indices for `terms` using the
    /// inverted token index, or returns `None` when a linear arena scan is cheaper/required.
    fn candidate_indices(&self, terms: &[&str]) -> Option<Vec<u32>> {
        if self.token_index.is_empty() || self.token_index.len() > MAX_INDEXED_VOCAB_SCAN {
            return None;
        }

        let mut sub_tokens: Vec<&str> = Vec::with_capacity(terms.len() * 2);
        for term in terms {
            let before = sub_tokens.len();
            collect_alnum_tokens(term, &mut sub_tokens);
            if sub_tokens.len() == before {
                // Term contains only punctuation; fall back to full arena scan.
                return None;
            }
        }
        sub_tokens.sort_unstable();
        sub_tokens.dedup();

        // Gather matching posting lists per sub-token and evaluate smallest sets first.
        let mut per_token_lists: Vec<Vec<&[u32]>> = Vec::with_capacity(sub_tokens.len());
        let mut estimated_sizes: Vec<(usize, usize)> = Vec::with_capacity(sub_tokens.len());

        for (slot, sub) in sub_tokens.iter().enumerate() {
            let mut lists: Vec<&[u32]> = Vec::new();
            let mut sum_len = 0usize;
            for (vocab_key, postings) in &self.token_index {
                if vocab_key.contains(*sub) {
                    sum_len += postings.len();
                    lists.push(postings.as_slice());
                }
            }
            if lists.is_empty() {
                return Some(Vec::new());
            }
            estimated_sizes.push((sum_len, slot));
            per_token_lists.push(lists);
        }

        estimated_sizes.sort_unstable_by_key(|&(size, _)| size);

        // If even the smallest candidate set exceeds half the library, linear scan is faster.
        if estimated_sizes[0].0 > (self.tracks.len() / 2).max(256) {
            return None;
        }

        let mut current = union_sorted_slices(&per_token_lists[estimated_sizes[0].1]);
        for &(_, slot) in &estimated_sizes[1..] {
            if current.is_empty() {
                break;
            }
            let next = union_sorted_slices(&per_token_lists[slot]);
            current = intersect_sorted(&current, &next);
        }

        Some(current)
    }
}

#[async_trait]
impl MusicProvider for SyntheticProvider {
    fn id(&self) -> ProviderId {
        self.provider_id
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
        PolicyGate::default_for(self.provider_id)
    }

    fn account_status(&self) -> AccountStatus {
        AccountStatus::Connected {
            display_name: format!("Synthetic Benchmark ({} tracks)", self.tracks.len()),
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
        let single_term = if terms.len() == 1 {
            Some(terms[0])
        } else {
            None
        };

        let mut matched_tracks = Vec::with_capacity(limit.min(self.tracks.len()));
        let mut total_matches: usize = 0;

        let mut albums: Vec<Album> = Vec::new();
        let mut seen_albums: HashMap<(&str, &str), usize> = HashMap::new();
        let mut artists: Vec<Artist> = Vec::new();
        let mut seen_artists: HashSet<&str> = HashSet::new();

        let mut visit_idx = |idx: usize| {
            let haystack = self.haystack(idx);
            let is_match = match single_term {
                Some(term) => haystack.contains(term),
                None => terms.iter().all(|term| haystack.contains(term)),
            };
            if !is_match {
                return;
            }

            let track = &self.tracks[idx];
            if total_matches >= offset && matched_tracks.len() < limit {
                matched_tracks.push(track.clone());
            }

            let album_key = (track.artist.as_str(), track.album.as_str());
            if let Some(&album_idx) = seen_albums.get(&album_key) {
                albums[album_idx].track_count = albums[album_idx].track_count.saturating_add(1);
            } else if albums.len() < MAX_SEARCH_ENTITY_SUMMARY {
                let album_idx = albums.len();
                seen_albums.insert(album_key, album_idx);
                albums.push(Album {
                    id: TrackRef::new(
                        self.provider_id,
                        self.account_id.clone(),
                        format!("album:{}:{}", track.artist, track.album),
                    ),
                    title: track.album.clone(),
                    artist: track.artist.clone(),
                    year: track.year,
                    track_count: 1,
                    artwork: track.artwork.clone(),
                });
            }

            if artists.len() < MAX_SEARCH_ENTITY_SUMMARY
                && seen_artists.insert(track.artist.as_str())
            {
                artists.push(Artist {
                    id: TrackRef::new(
                        self.provider_id,
                        self.account_id.clone(),
                        format!("artist:{}", track.artist),
                    ),
                    name: track.artist.clone(),
                    album_count: None,
                });
            }

            total_matches += 1;
        };

        if let Some(candidates) = self.candidate_indices(&terms) {
            for idx in candidates {
                visit_idx(idx as usize);
            }
        } else {
            for idx in 0..self.tracks.len() {
                visit_idx(idx);
            }
        }

        let playlists: Vec<Playlist> = self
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
        Ok(paginate_slice(&self.tracks, offset, limit))
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let offset = parse_offset_cursor(&page.cursor)?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        Ok(paginate_slice(&self.playlists, offset, limit))
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != self.provider_id {
            return Err(ProviderError::InvalidInput(format!(
                "SyntheticProvider ({}) cannot resolve track for provider {}",
                self.provider_id, track.provider
            )));
        }

        if !self.track_index.contains_key(&track.opaque_id) {
            return Err(ProviderError::InvalidInput(format!(
                "synthetic track not found: {}",
                track.opaque_id
            )));
        }

        Ok(PlaybackSource::NativeFile {
            path: format!(
                "synthetic://{}/{}",
                track.account_scope.as_str(),
                track.opaque_id
            ),
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

fn push_lowercased(dst: &mut String, s: &str) {
    if s.is_ascii() {
        for b in s.bytes() {
            dst.push(b.to_ascii_lowercase() as char);
        }
    } else {
        dst.push_str(&s.to_lowercase());
    }
}

fn collect_alnum_tokens<'a>(text: &'a str, out: &mut Vec<&'a str>) {
    let mut start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take() {
            out.push(&text[s..idx]);
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
}

fn union_sorted_slices(lists: &[&[u32]]) -> Vec<u32> {
    if lists.len() == 1 {
        return lists[0].to_vec();
    }
    let total: usize = lists.iter().map(|l| l.len()).sum();
    let mut merged = Vec::with_capacity(total);
    for list in lists {
        merged.extend_from_slice(list);
    }
    merged.sort_unstable();
    merged.dedup();
    merged
}

fn intersect_sorted(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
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
    let next_cursor = if end < total {
        Some(end.to_string())
    } else {
        None
    };

    Page {
        items: items[offset..end].to_vec(),
        next_cursor,
        total: Some(total as u64),
    }
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn coprime_step(preferred: usize, len: usize) -> usize {
    if len <= 1 {
        return 1;
    }
    let mut step = preferred.max(1) % len;
    if step == 0 {
        step = 1;
    }
    while gcd(step, len) != 1 {
        step = (step + 1) % len;
        if step == 0 {
            step = 1;
        }
    }
    step
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn presets_are_deterministic_and_zero_network() {
        let a = SyntheticProvider::preset_1k();
        let b = SyntheticProvider::preset_1k();
        assert_eq!(a.track_count(), PRESET_1K);
        assert_eq!(a.tracks(), b.tracks());
        assert_eq!(a.playlist_count(), PLAYLIST_TEMPLATES.len());

        let ten_k = SyntheticProvider::preset_10k();
        assert_eq!(ten_k.track_count(), PRESET_10K);
    }

    #[tokio::test]
    async fn hundred_k_indexed_search_matches_linear_scan_and_paginates() {
        let provider = SyntheticProvider::preset_100k();
        assert_eq!(provider.track_count(), PRESET_100K);
        assert_eq!(provider.id(), ProviderId::Local);
        assert!(provider.capabilities().search);

        // Multi-term, single-term, and mid-word substring queries against 100k tracks.
        let sample = &provider.tracks()[42_424];
        let queries = [
            sample.artist.clone(),
            format!("{} {}", sample.title, sample.artist),
            "nocturn".to_string(),
            "vol. 7".to_string(),
            "zzzz_no_match_999".to_string(),
        ];

        for query in &queries {
            let started = Instant::now();
            let res = provider
                .search(query, PageRequest::new(50))
                .await
                .expect("indexed search should succeed");
            let elapsed = started.elapsed();

            // Verify exact equivalence against brute-force scan over all 100k tracks.
            let lower = query.to_lowercase();
            let terms: Vec<&str> = lower.split_whitespace().collect();
            let brute_total = (0..provider.track_count())
                .filter(|&i| {
                    let h = provider.haystack(i);
                    terms.iter().all(|t| h.contains(t))
                })
                .count();

            assert_eq!(
                res.tracks.total,
                Some(brute_total as u64),
                "indexed search total mismatch for query '{query}'"
            );
            assert!(
                elapsed.as_millis() < 250,
                "100k indexed search for '{query}' took {}ms",
                elapsed.as_millis()
            );
        }

        // Pagination and playback resolution.
        let p1 = provider
            .library_tracks(PageRequest::new(100))
            .await
            .expect("page 1");
        assert_eq!(p1.len(), 100);
        assert_eq!(p1.total, Some(PRESET_100K as u64));
        assert_eq!(p1.next_cursor.as_deref(), Some("100"));

        let resolved = provider
            .resolve_playback(&sample.id)
            .await
            .expect("resolve existing synthetic track");
        assert!(matches!(resolved, PlaybackSource::NativeFile { .. }));

        let wrong = TrackRef::new(ProviderId::Radio, AccountId::new("a"), "x");
        assert!(matches!(
            provider.resolve_playback(&wrong).await,
            Err(ProviderError::InvalidInput(_))
        ));
    }
}
