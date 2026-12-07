use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Canonical music provider identifier across the entire player.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProviderId {
    Local,
    Radio,
    Subsonic,
    Jellyfin,
    Plex,
    Bandcamp,
    YouTubeMusic,
    Spotify,
    AppleMusic,
    Tidal,
    SoundCloud,
    Deezer,
    Qobuz,
    AmazonMusic,
}

impl ProviderId {
    const ALL: [ProviderId; 14] = [
        ProviderId::Local,
        ProviderId::Radio,
        ProviderId::Subsonic,
        ProviderId::Jellyfin,
        ProviderId::Plex,
        ProviderId::Bandcamp,
        ProviderId::YouTubeMusic,
        ProviderId::Spotify,
        ProviderId::AppleMusic,
        ProviderId::Tidal,
        ProviderId::SoundCloud,
        ProviderId::Deezer,
        ProviderId::Qobuz,
        ProviderId::AmazonMusic,
    ];

    /// Stable lowercase identifier suitable for storage keys and serialization.
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderId::Local => "local",
            ProviderId::Radio => "radio",
            ProviderId::Subsonic => "subsonic",
            ProviderId::Jellyfin => "jellyfin",
            ProviderId::Plex => "plex",
            ProviderId::Bandcamp => "bandcamp",
            ProviderId::YouTubeMusic => "youtube_music",
            ProviderId::Spotify => "spotify",
            ProviderId::AppleMusic => "apple_music",
            ProviderId::Tidal => "tidal",
            ProviderId::SoundCloud => "soundcloud",
            ProviderId::Deezer => "deezer",
            ProviderId::Qobuz => "qobuz",
            ProviderId::AmazonMusic => "amazon_music",
        }
    }

    /// Human-readable display name for UI presentation.
    pub fn display_name(&self) -> &'static str {
        match self {
            ProviderId::Local => "Local Files",
            ProviderId::Radio => "Internet Radio",
            ProviderId::Subsonic => "Subsonic / Navidrome",
            ProviderId::Jellyfin => "Jellyfin",
            ProviderId::Plex => "Plex",
            ProviderId::Bandcamp => "Bandcamp",
            ProviderId::YouTubeMusic => "YouTube Music",
            ProviderId::Spotify => "Spotify",
            ProviderId::AppleMusic => "Apple Music",
            ProviderId::Tidal => "TIDAL",
            ProviderId::SoundCloud => "SoundCloud",
            ProviderId::Deezer => "Deezer",
            ProviderId::Qobuz => "Qobuz",
            ProviderId::AmazonMusic => "Amazon Music",
        }
    }

    /// Returns all 14 known provider variants in canonical order.
    pub fn all() -> &'static [ProviderId] {
        &Self::ALL
    }
}

impl fmt::Display for ProviderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProviderId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "local" => Ok(ProviderId::Local),
            "radio" => Ok(ProviderId::Radio),
            "subsonic" => Ok(ProviderId::Subsonic),
            "jellyfin" => Ok(ProviderId::Jellyfin),
            "plex" => Ok(ProviderId::Plex),
            "bandcamp" => Ok(ProviderId::Bandcamp),
            "youtube_music" => Ok(ProviderId::YouTubeMusic),
            "spotify" => Ok(ProviderId::Spotify),
            "apple_music" => Ok(ProviderId::AppleMusic),
            "tidal" => Ok(ProviderId::Tidal),
            "soundcloud" => Ok(ProviderId::SoundCloud),
            "deezer" => Ok(ProviderId::Deezer),
            "qobuz" => Ok(ProviderId::Qobuz),
            "amazon_music" => Ok(ProviderId::AmazonMusic),
            other => Err(format!("unknown provider id: {other}")),
        }
    }
}

/// Scoped account identifier for partitioning data and credentials per provider account.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AccountId(pub String);

impl AccountId {
    /// Creates a new `AccountId` from any string-like value.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Returns the default account scope used for local files and unauthenticated sources.
    pub fn local_default() -> Self {
        Self("local".to_string())
    }

    /// Returns the account identifier as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for AccountId {
    fn default() -> Self {
        Self::local_default()
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for AccountId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for AccountId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

/// Globally unique, provider-scoped reference to a media entity.
///
/// Identity equality strictly uses `(provider, account_scope, opaque_id)` —
/// provider identities are never merged by track title or metadata alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrackRef {
    pub provider: ProviderId,
    pub account_scope: AccountId,
    pub opaque_id: String,
}

impl TrackRef {
    /// Constructs a new `TrackRef`.
    pub fn new(
        provider: ProviderId,
        account_scope: AccountId,
        opaque_id: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            account_scope,
            opaque_id: opaque_id.into(),
        }
    }

    /// Convenience constructor for a local track reference under the default local account.
    pub fn local(opaque_id: impl Into<String>) -> Self {
        Self::new(ProviderId::Local, AccountId::local_default(), opaque_id)
    }
}

/// Reference to cover artwork for a track, album, or playlist.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArtworkRef {
    #[default]
    None,
    LocalPath(String),
    RemoteHttps(String),
}

/// Canonical track metadata representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackRef,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: u64,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub artwork: ArtworkRef,
    pub codec: Option<String>,
    pub sample_rate_hz: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub external_url: Option<String>,
    pub attribution: Option<String>,
    pub replay_gain_db: Option<i32>,
}

/// Canonical album metadata representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    pub id: TrackRef,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub track_count: u32,
    pub artwork: ArtworkRef,
}

/// Canonical artist metadata representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    pub id: TrackRef,
    pub name: String,
    pub album_count: Option<u32>,
}

/// Canonical playlist metadata representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: TrackRef,
    pub name: String,
    pub description: Option<String>,
    pub owner: Option<String>,
    pub track_count: u32,
    pub tracks: Vec<Track>,
    pub editable: bool,
}

/// Top-level UI layout preset.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LayoutMode {
    #[default]
    Library,
    Discovery,
    Classic,
}

/// User color theme preference.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemePreference {
    #[default]
    System,
    Dark,
    Light,
}

/// UI spacing and row density preference.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiDensity {
    #[default]
    Comfortable,
    Compact,
}

/// Underlying mechanism used to play audio for a provider.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PlaybackBackend {
    NativeAuthorized,
    OfficialSdk,
    RemoteControl,
    Preview,
    ExternalLink,
    #[default]
    Unavailable,
}

/// Resolved playback source returned by a provider for a track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackSource {
    NativeFile {
        path: String,
    },
    AuthorizedHttpStream {
        url: String,
        content_type: Option<String>,
        is_live: bool,
    },
    OfficialSdkToken {
        provider: ProviderId,
        media_id: String,
    },
    RemoteDevice {
        provider: ProviderId,
        device_id: String,
        device_name: String,
    },
    PreviewStream {
        url: String,
        max_duration_ms: u64,
    },
    ExternalOnly {
        url: String,
        reason: String,
    },
    Blocked {
        reason: String,
        adr_ref: String,
    },
}

/// Connection/authorization status of a provider account.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AccountStatus {
    #[default]
    Disconnected,
    Connected {
        display_name: String,
    },
    NeedsRefresh {
        reason: String,
    },
    Restricted {
        reason: String,
    },
    Blocked {
        reason: String,
        adr_ref: String,
    },
}

/// Feature and playback capability flags reported by a provider.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CapabilitySet {
    pub search: bool,
    pub library: bool,
    pub playlists: bool,
    pub likes: bool,
    pub playlist_mutations: bool,
    pub seek: bool,
    pub background_playback: bool,
    pub quality_selection: bool,
    pub offline_cache: bool,
    pub dsp_allowed: bool,
    pub playback_backend: PlaybackBackend,
}

/// Queue repeat behavior.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

/// Current playback lifecycle state of the player actor.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlayerState {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Buffering,
    Ended,
    Error(String),
}

/// Monotonically increasing generation identifier used to discard stale async callbacks.
#[derive(
    Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct GenerationId(pub u64);

impl GenerationId {
    /// Returns the next strictly greater generation identifier.
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// Returns the underlying integer value.
    pub fn value(self) -> u64 {
        self.0
    }
}

/// Exclusive ownership token for active audio playback.
///
/// Only one provider and account may hold a `PlaybackLease` at any point in time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackLease {
    pub provider: ProviderId,
    pub account: AccountId,
    pub generation: GenerationId,
    pub backend: PlaybackBackend,
}

/// Commands accepted by [`crate::actor::PlayerActor`].
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlayerCommand {
    PlayTrack(Track),
    TogglePlayPause,
    Pause,
    Resume,
    Stop,
    Next,
    Previous,
    SeekMs(u64),
    SetVolume(f32),
    ToggleMute,
    SetRepeat(RepeatMode),
    SetShuffle(bool),
    SwitchProvider {
        provider: ProviderId,
        account: AccountId,
    },
    ReconcileRemoteState {
        generation: GenerationId,
        state: PlayerState,
        position_ms: u64,
    },
}

/// Events emitted by [`crate::actor::PlayerActor`] in response to commands.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerEvent {
    StateChanged(PlayerState),
    TrackChanged(Option<Track>),
    PositionUpdated { position_ms: u64, duration_ms: u64 },
    LeaseChanged(Option<PlaybackLease>),
    QueueChanged,
    Error(String),
}
