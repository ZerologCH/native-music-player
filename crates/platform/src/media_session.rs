//! OS media session integration (Windows SMTC, Linux MPRIS, and headless Noop).
//!
//! This module defines the platform-agnostic [`MediaSessionBridge`] contract and
//! inbound [`PlatformEvent`] / [`MediaKeyEvent`] types, along with:
//! - [`NoopMediaSession`] for headless environments and deterministic tests,
//! - [`SmtcBridgeStub`] defining the Windows SMTC integration boundary, and
//! - [`MprisBridgeStub`] defining the Linux MPRIS D-Bus integration boundary.

use nmp_core::{PlayerState, Track};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Now-playing metadata published to the host OS media session overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaMetadata {
    /// Track title.
    pub title: String,
    /// Primary artist display string.
    pub artist: String,
    /// Album title (may be empty for radio/singles).
    pub album: String,
    /// Track duration in milliseconds (`0` for live/unknown duration).
    pub duration_ms: u64,
    /// Human-readable provider attribution label (e.g. `"Local Library"`, `"Subsonic"`).
    pub provider_label: String,
}

impl MediaMetadata {
    /// Builds OS media session metadata from a core [`Track`].
    pub fn from_track(track: &Track) -> Self {
        Self {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration_ms: track.duration_ms,
            provider_label: track.id.provider.display_name().to_owned(),
        }
    }
}

/// Playback transport status reported to OS media controls.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaPlaybackStatus {
    /// Playback is stopped or idle.
    #[default]
    Stopped,
    /// Audio is actively playing.
    Playing,
    /// Audio is paused at a retained position.
    Paused,
}

impl MediaPlaybackStatus {
    /// Maps a core [`PlayerState`] into an OS media transport status.
    pub fn from_player_state(state: &PlayerState) -> Self {
        match state {
            PlayerState::Playing => Self::Playing,
            PlayerState::Paused => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Hardware media key or OS transport control event delivered to the application.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaKeyEvent {
    /// Toggle play/pause state.
    PlayPause,
    /// Explicitly start or resume playback.
    Play,
    /// Explicitly pause playback.
    Pause,
    /// Stop playback.
    Stop,
    /// Advance to the next track.
    Next,
    /// Go to the previous track (or restart current track).
    Previous,
    /// Relative seek offset in milliseconds (positive = forward, negative = backward).
    SeekDeltaMs(i64),
}

/// Platform-level lifecycle and hardware events forwarded into the desktop event loop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlatformEvent {
    /// Inbound media key or OS transport control action.
    MediaKey(MediaKeyEvent),
    /// Host OS is entering sleep/suspend; playback should pause cleanly.
    SystemSuspend,
    /// Host OS resumed from sleep/suspend; never auto-resume unprompted.
    SystemResume,
    /// Default or active audio output device changed (contains device name/identifier).
    AudioDeviceChanged(String),
}

/// Snapshot of the last state published through a [`MediaSessionBridge`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaSessionState {
    /// Last published metadata, or `None` when cleared/empty.
    pub metadata: Option<MediaMetadata>,
    /// Last published transport status.
    pub status: MediaPlaybackStatus,
    /// Last published playback position in milliseconds.
    pub position_ms: u64,
    /// Monotonic counter of bridge calls (`set_metadata`, `set_status`, `clear`).
    pub update_count: u64,
}

/// Trait abstracting OS now-playing / media transport control integration.
///
/// Implementations must be non-blocking and safe to call from the UI or player
/// coordination thread without throwing panics if the host desktop lacks a
/// media session daemon.
pub trait MediaSessionBridge: Send + Sync {
    /// Short identifier for diagnostics and logging (e.g. `"noop"`, `"windows-smtc-stub"`).
    fn backend_name(&self) -> &'static str;

    /// Publishes updated track metadata to the OS media session.
    fn set_metadata(&self, meta: &MediaMetadata);

    /// Publishes updated playback status and current position in milliseconds.
    fn set_status(&self, status: MediaPlaybackStatus, position_ms: u64);

    /// Clears published metadata and resets status to [`MediaPlaybackStatus::Stopped`].
    fn clear(&self);
}

/// Headless/in-memory [`MediaSessionBridge`] implementation that records the
/// latest state for deterministic testing and environments without desktop
/// media transport controls.
#[derive(Debug, Default)]
pub struct NoopMediaSession {
    state: Mutex<MediaSessionState>,
}

impl NoopMediaSession {
    /// Creates a new [`NoopMediaSession`] in the stopped/empty state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cloned snapshot of the recorded media session state.
    pub fn snapshot(&self) -> MediaSessionState {
        self.state.lock().clone()
    }

    /// Returns the most recently published metadata, if any.
    pub fn last_metadata(&self) -> Option<MediaMetadata> {
        self.state.lock().metadata.clone()
    }

    /// Returns the most recently published playback status.
    pub fn last_status(&self) -> MediaPlaybackStatus {
        self.state.lock().status
    }

    /// Returns the most recently published playback position in milliseconds.
    pub fn last_position_ms(&self) -> u64 {
        self.state.lock().position_ms
    }
}

impl MediaSessionBridge for NoopMediaSession {
    fn backend_name(&self) -> &'static str {
        "noop"
    }

    fn set_metadata(&self, meta: &MediaMetadata) {
        let mut guard = self.state.lock();
        guard.metadata = Some(meta.clone());
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::debug!(
            backend = self.backend_name(),
            title = %meta.title,
            artist = %meta.artist,
            provider = %meta.provider_label,
            "media session metadata updated"
        );
    }

    fn set_status(&self, status: MediaPlaybackStatus, position_ms: u64) {
        let mut guard = self.state.lock();
        guard.status = status;
        guard.position_ms = position_ms;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::debug!(
            backend = self.backend_name(),
            ?status,
            position_ms,
            "media session status updated"
        );
    }

    fn clear(&self) {
        let mut guard = self.state.lock();
        guard.metadata = None;
        guard.status = MediaPlaybackStatus::Stopped;
        guard.position_ms = 0;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::debug!(backend = self.backend_name(), "media session cleared");
    }
}

/// Windows System Media Transport Controls (SMTC) integration boundary stub.
///
/// # Native Integration Contract
///
/// A full Windows native backend replaces the internal state-only recording
/// with WinRT `Windows.Media.SystemMediaTransportControls` calls bound to the
/// application `HWND` via `ISystemMediaTransportControlsInterop::GetForWindow`:
///
/// - **Outbound metadata (`set_metadata`)**:
///   Updates `SystemMediaTransportControlsDisplayUpdater`:
///   - `Type = MediaPlaybackType::Music`
///   - `MusicProperties.Title = meta.title`
///   - `MusicProperties.Artist = meta.artist`
///   - `MusicProperties.AlbumTitle = meta.album`
///   - `TimelineProperties.EndTime = Duration::from_millis(meta.duration_ms)`
///   - Commits atomically via `DisplayUpdater.Update()`.
/// - **Outbound status (`set_status`)**:
///   Maps [`MediaPlaybackStatus`] to `MediaPlaybackStatus::{Stopped, Playing, Paused}`
///   and updates `TimelineProperties.Position = Duration::from_millis(position_ms)`.
/// - **Clear (`clear`)**:
///   Calls `DisplayUpdater.ClearAll()`, sets `PlaybackStatus = Stopped`, and disables
///   active transport buttons when no track is loaded.
/// - **Inbound events**:
///   Subscribes to `ButtonPressed` (`Play`, `Pause`, `Stop`, `Next`, `Previous`) and
///   `PlaybackPositionChangeRequested`, forwarding them as [`PlatformEvent::MediaKey`].
///
/// This stub preserves the exact trait boundary and records state in memory so
/// the MIT workspace compiles cleanly on all targets without requiring WinRT
/// projection crates by default.
#[derive(Debug, Default)]
pub struct SmtcBridgeStub {
    state: Mutex<MediaSessionState>,
}

impl SmtcBridgeStub {
    /// Creates a new Windows SMTC contract stub.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cloned snapshot of the last state published to this stub.
    pub fn snapshot(&self) -> MediaSessionState {
        self.state.lock().clone()
    }
}

impl MediaSessionBridge for SmtcBridgeStub {
    fn backend_name(&self) -> &'static str {
        "windows-smtc-stub"
    }

    fn set_metadata(&self, meta: &MediaMetadata) {
        let mut guard = self.state.lock();
        guard.metadata = Some(meta.clone());
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(
            backend = self.backend_name(),
            title = %meta.title,
            artist = %meta.artist,
            album = %meta.album,
            duration_ms = meta.duration_ms,
            provider = %meta.provider_label,
            "SMTC stub recorded metadata update"
        );
    }

    fn set_status(&self, status: MediaPlaybackStatus, position_ms: u64) {
        let mut guard = self.state.lock();
        guard.status = status;
        guard.position_ms = position_ms;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(
            backend = self.backend_name(),
            ?status,
            position_ms,
            "SMTC stub recorded status update"
        );
    }

    fn clear(&self) {
        let mut guard = self.state.lock();
        guard.metadata = None;
        guard.status = MediaPlaybackStatus::Stopped;
        guard.position_ms = 0;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(backend = self.backend_name(), "SMTC stub cleared state");
    }
}

/// Default well-known MPRIS D-Bus service name for ZeroLog Native Music Player.
pub const DEFAULT_MPRIS_BUS_NAME: &str = "org.mpris.MediaPlayer2.zerolog_music_player";

/// Linux MPRIS 2 D-Bus integration boundary stub.
///
/// # Native Integration Contract
///
/// A full Linux native backend exports the D-Bus object at
/// `/org/mpris/MediaPlayer2` under [`DEFAULT_MPRIS_BUS_NAME`] (or an
/// instance-qualified bus name) implementing `org.mpris.MediaPlayer2` and
/// `org.mpris.MediaPlayer2.Player`:
///
/// - **Outbound metadata (`set_metadata`)**:
///   Populates the `Metadata` property dictionary (`a{sv}`) and emits
///   `org.freedesktop.DBus.Properties.PropertiesChanged`:
///   - `mpris:trackid` -> synthetic object path
///   - `xesam:title` -> `meta.title`
///   - `xesam:artist` -> `[meta.artist]`
///   - `xesam:album` -> `meta.album`
///   - `mpris:length` -> `meta.duration_ms * 1_000` (microseconds, `i64`)
/// - **Outbound status (`set_status`)**:
///   Updates `PlaybackStatus` (`"Stopped"`, `"Playing"`, `"Paused"`) and
///   `Position` (`position_ms * 1_000` microseconds) and emits `PropertiesChanged`.
/// - **Clear (`clear`)**:
///   Clears `Metadata` to an empty map, sets `PlaybackStatus = "Stopped"`, and
///   resets `Position = 0`.
/// - **Inbound D-Bus methods**:
///   Maps `Play`, `Pause`, `PlayPause`, `Stop`, `Next`, `Previous`, and
///   `Seek(offset_us)` (converted via `offset_us / 1_000`) to
///   [`PlatformEvent::MediaKey`].
///
/// This stub preserves the exact trait boundary and records state in memory so
/// headless CI and non-D-Bus environments work reliably with zero runtime
/// failures.
#[derive(Debug)]
pub struct MprisBridgeStub {
    bus_name: String,
    state: Mutex<MediaSessionState>,
}

impl Default for MprisBridgeStub {
    fn default() -> Self {
        Self::new()
    }
}

impl MprisBridgeStub {
    /// Creates a new Linux MPRIS contract stub with [`DEFAULT_MPRIS_BUS_NAME`].
    pub fn new() -> Self {
        Self::with_bus_name(DEFAULT_MPRIS_BUS_NAME)
    }

    /// Creates a new Linux MPRIS contract stub with a custom D-Bus service name.
    pub fn with_bus_name(bus_name: impl Into<String>) -> Self {
        Self {
            bus_name: bus_name.into(),
            state: Mutex::new(MediaSessionState::default()),
        }
    }

    /// Returns the configured MPRIS D-Bus well-known name.
    pub fn bus_name(&self) -> &str {
        &self.bus_name
    }

    /// Returns a cloned snapshot of the last state published to this stub.
    pub fn snapshot(&self) -> MediaSessionState {
        self.state.lock().clone()
    }
}

impl MediaSessionBridge for MprisBridgeStub {
    fn backend_name(&self) -> &'static str {
        "linux-mpris-stub"
    }

    fn set_metadata(&self, meta: &MediaMetadata) {
        let mut guard = self.state.lock();
        guard.metadata = Some(meta.clone());
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(
            backend = self.backend_name(),
            bus_name = %self.bus_name,
            title = %meta.title,
            artist = %meta.artist,
            album = %meta.album,
            duration_ms = meta.duration_ms,
            provider = %meta.provider_label,
            "MPRIS stub recorded metadata update"
        );
    }

    fn set_status(&self, status: MediaPlaybackStatus, position_ms: u64) {
        let mut guard = self.state.lock();
        guard.status = status;
        guard.position_ms = position_ms;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(
            backend = self.backend_name(),
            bus_name = %self.bus_name,
            ?status,
            position_ms,
            "MPRIS stub recorded status update"
        );
    }

    fn clear(&self) {
        let mut guard = self.state.lock();
        guard.metadata = None;
        guard.status = MediaPlaybackStatus::Stopped;
        guard.position_ms = 0;
        guard.update_count = guard.update_count.saturating_add(1);
        tracing::trace!(
            backend = self.backend_name(),
            bus_name = %self.bus_name,
            "MPRIS stub cleared state"
        );
    }
}

/// Constructs the default [`MediaSessionBridge`] for the current target OS.
///
/// - Windows: [`SmtcBridgeStub`]
/// - Linux: [`MprisBridgeStub`]
/// - Other targets (macOS, BSD, headless): [`NoopMediaSession`]
pub fn default_media_session() -> Box<dyn MediaSessionBridge> {
    #[cfg(target_os = "windows")]
    {
        Box::new(SmtcBridgeStub::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(MprisBridgeStub::new())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Box::new(NoopMediaSession::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_metadata() -> MediaMetadata {
        MediaMetadata {
            title: "Midnight Signal".to_owned(),
            artist: "Alpine Waves".to_owned(),
            album: "Analog Horizons".to_owned(),
            duration_ms: 215_000,
            provider_label: "Local Library".to_owned(),
        }
    }

    #[test]
    fn noop_media_session_tracks_metadata_status_and_clear() {
        let session = NoopMediaSession::new();
        assert_eq!(session.backend_name(), "noop");
        assert_eq!(session.last_metadata(), None);
        assert_eq!(session.last_status(), MediaPlaybackStatus::Stopped);
        assert_eq!(session.last_position_ms(), 0);
        assert_eq!(session.snapshot().update_count, 0);

        let meta = sample_metadata();
        session.set_metadata(&meta);
        assert_eq!(session.last_metadata().as_ref(), Some(&meta));
        assert_eq!(session.snapshot().update_count, 1);

        session.set_status(MediaPlaybackStatus::Playing, 42_500);
        assert_eq!(session.last_status(), MediaPlaybackStatus::Playing);
        assert_eq!(session.last_position_ms(), 42_500);
        assert_eq!(session.snapshot().update_count, 2);

        session.set_status(MediaPlaybackStatus::Paused, 50_000);
        assert_eq!(session.last_status(), MediaPlaybackStatus::Paused);
        assert_eq!(session.last_position_ms(), 50_000);
        assert_eq!(session.snapshot().update_count, 3);

        session.clear();
        let snap = session.snapshot();
        assert_eq!(snap.metadata, None);
        assert_eq!(snap.status, MediaPlaybackStatus::Stopped);
        assert_eq!(snap.position_ms, 0);
        assert_eq!(snap.update_count, 4);
    }

    #[test]
    fn smtc_and_mpris_stubs_record_state_cleanly() {
        let meta = sample_metadata();

        let smtc = SmtcBridgeStub::new();
        assert_eq!(smtc.backend_name(), "windows-smtc-stub");
        smtc.set_metadata(&meta);
        smtc.set_status(MediaPlaybackStatus::Playing, 12_000);
        assert_eq!(smtc.snapshot().metadata.as_ref(), Some(&meta));
        assert_eq!(smtc.snapshot().status, MediaPlaybackStatus::Playing);
        assert_eq!(smtc.snapshot().position_ms, 12_000);
        smtc.clear();
        assert_eq!(smtc.snapshot().metadata, None);
        assert_eq!(smtc.snapshot().status, MediaPlaybackStatus::Stopped);

        let mpris = MprisBridgeStub::new();
        assert_eq!(mpris.backend_name(), "linux-mpris-stub");
        assert_eq!(mpris.bus_name(), DEFAULT_MPRIS_BUS_NAME);
        mpris.set_metadata(&meta);
        mpris.set_status(MediaPlaybackStatus::Paused, 99_000);
        assert_eq!(mpris.snapshot().metadata.as_ref(), Some(&meta));
        assert_eq!(mpris.snapshot().status, MediaPlaybackStatus::Paused);
        assert_eq!(mpris.snapshot().position_ms, 99_000);
        mpris.clear();
        assert_eq!(mpris.snapshot().metadata, None);
        assert_eq!(mpris.snapshot().position_ms, 0);
    }

    #[test]
    fn default_media_session_is_usable_via_trait_object() {
        let session = default_media_session();
        assert!(!session.backend_name().is_empty());
        session.set_metadata(&sample_metadata());
        session.set_status(MediaPlaybackStatus::Playing, 1_000);
        session.clear();
    }

    #[test]
    fn playback_status_maps_from_core_player_state() {
        assert_eq!(
            MediaPlaybackStatus::from_player_state(&PlayerState::Playing),
            MediaPlaybackStatus::Playing
        );
        assert_eq!(
            MediaPlaybackStatus::from_player_state(&PlayerState::Paused),
            MediaPlaybackStatus::Paused
        );
        assert_eq!(
            MediaPlaybackStatus::from_player_state(&PlayerState::Idle),
            MediaPlaybackStatus::Stopped
        );
        assert_eq!(
            MediaPlaybackStatus::from_player_state(&PlayerState::Ended),
            MediaPlaybackStatus::Stopped
        );
    }

    #[test]
    fn platform_event_variants_construct_cleanly() {
        let events = [
            PlatformEvent::MediaKey(MediaKeyEvent::PlayPause),
            PlatformEvent::MediaKey(MediaKeyEvent::SeekDeltaMs(-5_000)),
            PlatformEvent::SystemSuspend,
            PlatformEvent::SystemResume,
            PlatformEvent::AudioDeviceChanged("Built-in Audio".to_owned()),
        ];
        assert_eq!(events.len(), 5);
    }
}
