//! OS platform abstractions for ZeroLog Native Music Player (`nmp-platform`).
//!
//! Provides:
//! - [`media_session`]: OS media transport controls contract ([`MediaSessionBridge`]),
//!   inbound [`PlatformEvent`] / [`MediaKeyEvent`], [`NoopMediaSession`], and
//!   Windows SMTC / Linux MPRIS integration boundary stubs.
//! - [`single_instance`]: Atomic PID lockfile mutual exclusion ([`SingleInstanceGuard`])
//!   with stale-PID detection and automatic cleanup on [`Drop`].
//! - [`external_open`]: Strict `https://`-only URL validation
//!   ([`validate_external_https_url`]) and shell-free OS browser launching
//!   ([`open_external_https_url`]).
//! - [`tray`]: Strictly opt-in system tray configuration ([`TrayConfig`]) and
//!   actions ([`TrayAction`]).

pub mod external_open;
pub mod media_session;
pub mod single_instance;
pub mod tray;

use std::path::PathBuf;

use thiserror::Error;

/// Errors returned by OS platform operations in `nmp-platform`.
#[derive(Debug, Error)]
pub enum PlatformError {
    /// An external URL failed strict `https://` security validation.
    #[error("invalid external URL: {0}")]
    InvalidExternalUrl(String),

    /// Spawning the OS default browser opener failed.
    #[error("failed to open external HTTPS URL: {0}")]
    ExternalOpenFailed(String),

    /// Another live application instance already holds the single-instance lockfile.
    #[error("another instance is already running (pid: {:?}, lockfile: {})", pid, path.display())]
    AlreadyRunning {
        /// Path to the active lockfile.
        path: PathBuf,
        /// Process ID read from the lockfile, if available.
        pid: Option<u32>,
    },

    /// Filesystem I/O error while creating, reading, or removing the lockfile.
    #[error("single-instance lockfile I/O error: {0}")]
    LockIo(#[from] std::io::Error),

    /// Operation is not supported on the current target OS.
    #[error("unsupported platform operation: {0}")]
    Unsupported(String),
}

pub use external_open::{
    build_external_open_command, open_external_https_url, validate_external_https_url,
    ExternalOpenCommand, MAX_EXTERNAL_URL_LEN,
};
pub use media_session::{
    default_media_session, MediaKeyEvent, MediaMetadata, MediaPlaybackStatus, MediaSessionBridge,
    MediaSessionState, MprisBridgeStub, NoopMediaSession, PlatformEvent, SmtcBridgeStub,
    DEFAULT_MPRIS_BUS_NAME,
};
pub use single_instance::{default_lock_dir, SingleInstanceGuard, DEFAULT_LOCK_FILE_NAME};
pub use tray::{TrayAction, TrayConfig};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_root_reexports_all_public_types() {
        let cfg = TrayConfig::default();
        assert!(!cfg.enabled);
        assert!(!cfg.minimize_to_tray);
        let _action = TrayAction::TogglePlayPause;

        let session = NoopMediaSession::new();
        let meta = MediaMetadata {
            title: "Test Track".to_owned(),
            artist: "Test Artist".to_owned(),
            album: "Test Album".to_owned(),
            duration_ms: 180_000,
            provider_label: "Local".to_owned(),
        };
        session.set_metadata(&meta);
        session.set_status(MediaPlaybackStatus::Playing, 1_500);
        assert_eq!(session.last_metadata(), Some(meta));
        assert_eq!(session.last_status(), MediaPlaybackStatus::Playing);

        let _event = PlatformEvent::MediaKey(MediaKeyEvent::Next);
        let _default_bridge: Box<dyn MediaSessionBridge> = default_media_session();
        let _smtc = SmtcBridgeStub::new();
        let _mpris = MprisBridgeStub::new();

        let url = validate_external_https_url("https://zerolog.ch/music-player/")
            .expect("valid https url");
        assert_eq!(url.scheme(), "https");

        let dir = tempfile::tempdir().expect("tempdir");
        let guard = SingleInstanceGuard::acquire_in_dir(dir.path(), "reexport-test")
            .expect("acquire single instance");
        assert!(guard.lock_path().exists());
    }
}
