//! Deterministic synthetic track and playlist fixture generators.
//!
//! All generated metadata (artist names, album titles, track titles, playlists) is
//! 100% synthetic and MIT-licensed, designed for reproducible unit tests, storage
//! benchmarks, <100ms 10,000-track search tests, and virtualized UI list rendering.

use nmp_core::{AccountId, ArtworkRef, Playlist, ProviderId, Track, TrackRef};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

const ARTIST_ADJECTIVES: &[&str] = &[
    "Alpine", "Amber", "Arctic", "Autumn", "Boreal", "Cedar", "Cobalt", "Copper", "Coral",
    "Crimson", "Crystal", "Distant", "Drift", "Dusk", "Echo", "Emerald", "Fjord", "Glass",
    "Golden", "Granite", "Harbor", "Horizon", "Indigo", "Ivory", "Jade", "Lantern", "Lunar",
    "Meadow", "Midnight", "Misty", "Nordic", "Obsidian", "Ochre", "Opal", "Pebble", "Pine",
    "Polar", "Quartz", "Quiet", "River", "Saffron", "Silver", "Slate", "Solar", "Still", "Summit",
    "Timber", "Velvet", "Verdant", "Winter",
];

const ARTIST_NOUNS: &[&str] = &[
    "Acoustics",
    "Archive",
    "Atlas",
    "Beacon",
    "Cadence",
    "Chamber",
    "Chorus",
    "Circuit",
    "Collective",
    "Compass",
    "Consort",
    "Current",
    "Ensemble",
    "Field",
    "Foundry",
    "Frequency",
    "Garden",
    "Harmonics",
    "Hollow",
    "Index",
    "Instruments",
    "Interval",
    "Kinetic",
    "Loom",
    "Machine",
    "Meridian",
    "Motif",
    "Network",
    "Nocturne",
    "Observatory",
    "Octet",
    "Orchard",
    "Orchestra",
    "Oscillator",
    "Passage",
    "Pavilion",
    "Pendulum",
    "Pulse",
    "Quartet",
    "Resonance",
    "Ridge",
    "Signal",
    "Sinfonia",
    "Sketchbook",
    "Sonics",
    "Studio",
    "Synthesis",
    "Telemetry",
    "Terrace",
    "Workshop",
];

const ALBUM_PREFIXES: &[&str] = &[
    "Acoustic",
    "Analog",
    "Ambient",
    "Chamber",
    "Chromatic",
    "Coastal",
    "Collected",
    "Daybreak",
    "Digital",
    "Evening",
    "Field",
    "Floating",
    "Harmonic",
    "Highland",
    "Kinetic",
    "Late",
    "Linear",
    "Lowland",
    "Magnetic",
    "Minimal",
    "Modern",
    "Modular",
    "Morning",
    "Nocturnal",
    "Northern",
    "Open",
    "Parallel",
    "Pastoral",
    "Quiet",
    "Resonant",
    "Seasonal",
    "Silent",
    "Southern",
    "Spectral",
    "Static",
    "Subtle",
    "Thermal",
    "Tidal",
    "Transit",
    "Winter",
];

const ALBUM_NOUNS: &[&str] = &[
    "Sketches",
    "Studies",
    "Transmissions",
    "Landscapes",
    "Intervals",
    "Sessions",
    "Tapes",
    "Etudes",
    "Diagrams",
    "Postcards",
    "Fragments",
    "Variations",
    "Chronicles",
    "Sequences",
    "Impressions",
    "Blueprints",
    "Catalog",
    "Preludes",
    "Suites",
    "Reflections",
    "Notebooks",
    "Echoes",
    "Horizons",
    "Contours",
    "Textures",
    "Signals",
    "Passages",
    "Monographs",
    "Overtures",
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

/// Computes a deterministic 64-bit FNV-1a hash from provider and account identifiers.
///
/// Using FNV-1a instead of `DefaultHasher` guarantees identical seeds across
/// platforms, architectures, and Rust toolchain versions.
fn deterministic_seed(salt: &str, provider: ProviderId, account: &AccountId) -> u64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;

    let mut hash = FNV_OFFSET_BASIS;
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

/// Deterministically generates `count` realistic synthetic [`Track`] items for the
/// given `(provider, account)` scope.
///
/// Supports generating 10,000+ tracks in a few milliseconds for search performance
/// benchmarks (`<100ms` 10k search) and virtualized UI list tests. Calling this
/// function repeatedly with the same arguments always produces byte-for-byte
/// identical output.
pub fn generate_deterministic_tracks(
    provider: ProviderId,
    account: &AccountId,
    count: usize,
) -> Vec<Track> {
    let mut rng = StdRng::seed_from_u64(deterministic_seed("tracks-v1", provider, account));
    let mut tracks = Vec::with_capacity(count);

    // Group tracks into synthetic albums of 8..=14 tracks so album/artist browsing
    // and track_number/disc_number metadata look realistic.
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
            let adj = ARTIST_ADJECTIVES[rng.gen_range(0..ARTIST_ADJECTIVES.len())];
            let noun = ARTIST_NOUNS[rng.gen_range(0..ARTIST_NOUNS.len())];
            current_artist = format!("{adj} {noun}");

            let album_prefix = ALBUM_PREFIXES[rng.gen_range(0..ALBUM_PREFIXES.len())];
            let album_noun = ALBUM_NOUNS[rng.gen_range(0..ALBUM_NOUNS.len())];
            album_counter += 1;
            current_album = format!(
                "{album_prefix} {album_noun} Vol. {}",
                (album_counter % 12) + 1
            );

            current_year = rng.gen_range(1975..=2025);
            current_genre = GENRES[rng.gen_range(0..GENRES.len())];
            current_album_remaining = rng.gen_range(8..=14);
            current_track_in_album = 0;
            current_disc = if current_album_remaining > 12 {
                rng.gen_range(1..=2)
            } else {
                1
            };
        }

        current_track_in_album += 1;
        current_album_remaining -= 1;

        let t1 = TITLE_FIRST[rng.gen_range(0..TITLE_FIRST.len())];
        let t2 = TITLE_SECOND[rng.gen_range(0..TITLE_SECOND.len())];
        let title = if idx % 7 == 0 {
            format!("{t1} {t2} (Part {})", (idx % 4) + 1)
        } else {
            format!("{t1} {t2}")
        };

        // Codec, sample rate, and bitrate matched realistically across FLAC, MP3, Opus, WAV.
        let (codec, sample_rate_hz, bitrate_kbps) = match rng.gen_range(0u8..4u8) {
            0 => {
                let sr = match rng.gen_range(0u8..3u8) {
                    0 => 44_100,
                    1 => 48_000,
                    _ => 96_000,
                };
                let br = if sr == 96_000 { 2_400 } else { 980 };
                ("FLAC", sr, br)
            }
            1 => {
                let sr = if rng.gen_bool(0.7) { 44_100 } else { 48_000 };
                let br = match rng.gen_range(0u8..3u8) {
                    0 => 192,
                    1 => 256,
                    _ => 320,
                };
                ("MP3", sr, br)
            }
            2 => {
                let sr = 48_000;
                let br = match rng.gen_range(0u8..3u8) {
                    0 => 128,
                    1 => 160,
                    _ => 192,
                };
                ("Opus", sr, br)
            }
            _ => {
                let sr = match rng.gen_range(0u8..3u8) {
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

        let duration_ms: u64 = rng.gen_range(90_000..=420_000);
        let replay_gain_db = if idx % 5 == 0 {
            None
        } else {
            Some(rng.gen_range(-8..=4))
        };

        let opaque_id = format!(
            "{}-{}-track-{:06}",
            provider.as_str(),
            account.as_str(),
            idx
        );
        let (external_url, attribution) = if provider == ProviderId::Local {
            (None, None)
        } else {
            (
                Some(format!(
                    "https://example.com/{}/track/{:06}",
                    provider.as_str(),
                    idx
                )),
                Some(format!("Synthetic fixture for {}", provider.display_name())),
            )
        };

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
            external_url,
            attribution,
            replay_gain_db,
        });
    }

    tracks
}

/// Deterministically generates synthetic [`Playlist`] fixtures from an existing slice
/// of [`Track`] items for the given `(provider, account)` scope.
///
/// Returns an empty `Vec` if `tracks` is empty. Otherwise builds up to 8 themed
/// playlists whose track subsets are chosen deterministically from `tracks`.
pub fn generate_deterministic_playlists(
    provider: ProviderId,
    account: &AccountId,
    tracks: &[Track],
) -> Vec<Playlist> {
    if tracks.is_empty() {
        return Vec::new();
    }

    let mut rng = StdRng::seed_from_u64(deterministic_seed("playlists-v1", provider, account));
    let mut playlists = Vec::with_capacity(PLAYLIST_TEMPLATES.len());

    for (pl_idx, (name, description)) in PLAYLIST_TEMPLATES.iter().enumerate() {
        let max_size = tracks.len().min(50);
        let min_size = tracks.len().clamp(1, 5);
        let target_len = if min_size >= max_size {
            max_size
        } else {
            rng.gen_range(min_size..=max_size)
        };

        // Pick a deterministic stride/offset subset without duplicates.
        let mut selected = Vec::with_capacity(target_len);
        if pl_idx == 2 {
            // "High-Res Showcase": prefer lossless FLAC/WAV tracks when available.
            for track in tracks.iter() {
                if selected.len() >= target_len {
                    break;
                }
                if matches!(track.codec.as_deref(), Some("FLAC") | Some("WAV")) {
                    selected.push(track.clone());
                }
            }
        }

        if selected.is_empty() {
            let start = rng.gen_range(0..tracks.len());
            let step = coprime_step((pl_idx + 1).max(1), tracks.len());
            let mut cursor = start;
            let mut visited = 0usize;
            while selected.len() < target_len && visited < tracks.len() {
                selected.push(tracks[cursor].clone());
                cursor = (cursor + step) % tracks.len();
                visited += 1;
            }
        }

        let editable = provider == ProviderId::Local || pl_idx % 2 == 0;
        let opaque_id = format!(
            "{}-{}-playlist-{:03}",
            provider.as_str(),
            account.as_str(),
            pl_idx
        );

        playlists.push(Playlist {
            id: TrackRef {
                provider,
                account_scope: account.clone(),
                opaque_id,
            },
            name: (*name).to_string(),
            description: Some((*description).to_string()),
            owner: Some(account.as_str().to_string()),
            track_count: selected.len() as u32,
            tracks: selected,
            editable,
        });
    }

    playlists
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
