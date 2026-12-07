//! Core domain types, compliance policies, queue logic, playback actor state machine,
//! and safe playlist I/O validators for ZeroLog Native Music Player.

pub mod actor;
pub mod error;
pub mod playlist_io;
pub mod policy;
pub mod queue;
pub mod types;

pub use actor::PlayerActor;
pub use error::CoreError;
pub use playlist_io::{
    parse_m3u, parse_pls, validate_local_playlist_path, validate_remote_audio_url, PlaylistEntry,
};
pub use policy::{MultiServicePolicy, PolicyGate, PolicyStatus};
pub use queue::Queue;
pub use types::{
    AccountId, AccountStatus, Album, Artist, ArtworkRef, CapabilitySet, GenerationId, LayoutMode,
    PlaybackBackend, PlaybackLease, PlaybackSource, PlayerCommand, PlayerEvent, PlayerState,
    Playlist, ProviderId, RepeatMode, ThemePreference, Track, TrackRef, UiDensity,
};
