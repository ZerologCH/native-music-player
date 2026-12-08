//! Unified error types for `music-sdk`.

use thiserror::Error;

use crate::shortcuts::{KeyBinding, ShortcutAction};

/// Errors produced by [`crate::SdkEngine`], configuration validation, shortcut binding,
/// library maintenance, and renderer benchmark helpers.
#[derive(Debug, Error)]
pub enum SdkError {
    /// Accessibility font scale was non-finite or outside `0.85..=2.0`.
    #[error("invalid accessibility font scale {0}: expected a finite value within 0.85..=2.0")]
    InvalidFontScale(f32),

    /// Two distinct actions were assigned the same normalized keyboard shortcut.
    #[error(
        "shortcut conflict on `{binding}`: already bound to `{existing_action:?}`, cannot also bind `{requested_action:?}`"
    )]
    ShortcutConflict {
        /// Conflicting normalized key binding.
        binding: KeyBinding,
        /// Action already occupying the binding.
        existing_action: ShortcutAction,
        /// Action attempting to claim the binding.
        requested_action: ShortcutAction,
    },

    /// General invalid SDK configuration error.
    #[error("invalid SDK configuration: {0}")]
    InvalidConfiguration(String),

    /// Playlist revision history capacity must be at least 1.
    #[error("playlist history capacity must be at least 1 revision")]
    InvalidHistoryCapacity,

    /// Renderer benchmark harness configuration was invalid (e.g., 0 measured frames).
    #[error("invalid benchmark configuration: {0}")]
    InvalidBenchmarkConfig(String),

    /// Underlying SQLite storage subsystem error.
    #[error("storage error: {0}")]
    Storage(#[from] nmp_storage::StorageError),

    /// Underlying native audio engine error.
    #[error("audio error: {0}")]
    Audio(#[from] nmp_audio::AudioError),

    /// Underlying bounded GPU texture cache error.
    #[error("texture cache error: {0}")]
    TextureCache(#[from] nmp_gpu::TextureCacheError),
}
