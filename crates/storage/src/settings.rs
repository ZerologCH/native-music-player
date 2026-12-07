//! Persisted application settings and playback session models.

use nmp_core::{AccountId, LayoutMode, ProviderId, ThemePreference, UiDensity};
use serde::{Deserialize, Serialize};

/// Persisted user preferences for layout, appearance, audio DSP, and window geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub layout_mode: LayoutMode,
    pub theme: ThemePreference,
    pub density: UiDensity,
    pub font_scale: f32,
    pub sidebar_width: f32,
    pub show_queue: bool,
    pub gpu_preference: String,
    pub volume: f32,
    pub muted: bool,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; 10],
    pub replay_gain_enabled: bool,
    pub minimize_to_tray: bool,
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            layout_mode: LayoutMode::default(),
            theme: ThemePreference::default(),
            density: UiDensity::default(),
            font_scale: 1.0,
            sidebar_width: 240.0,
            show_queue: true,
            gpu_preference: "auto".to_string(),
            volume: 0.85,
            muted: false,
            eq_enabled: false,
            eq_gains_db: [0.0; 10],
            replay_gain_enabled: false,
            minimize_to_tray: false,
            window_width: 1280.0,
            window_height: 800.0,
        }
    }
}

impl AppSettings {
    /// Returns a copy with all numeric preferences clamped to safe finite ranges.
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        out.font_scale = clamp_finite(out.font_scale, 0.5, 3.0, 1.0);
        out.sidebar_width = clamp_finite(out.sidebar_width, 100.0, 800.0, 240.0);
        out.volume = clamp_finite(out.volume, 0.0, 1.0, 0.85);
        for gain in &mut out.eq_gains_db {
            *gain = clamp_finite(*gain, -24.0, 24.0, 0.0);
        }
        out.window_width = clamp_finite(out.window_width, 320.0, 7680.0, 1280.0);
        out.window_height = clamp_finite(out.window_height, 240.0, 4320.0, 800.0);
        if out.gpu_preference.trim().is_empty() {
            out.gpu_preference = "auto".to_string();
        }
        out
    }
}

/// Persisted single-provider playback session restored across application restarts.
///
/// Per specification ("kein unerwartetes Autoplay nach Neustart"), `autoplay_on_restart`
/// is unconditionally forced to `false` on both save and load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackSession {
    pub provider_id: ProviderId,
    pub account_id: AccountId,
    #[serde(default)]
    pub queue_track_ids: Vec<String>,
    #[serde(default)]
    pub current_index: Option<usize>,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub autoplay_on_restart: bool,
}

impl Default for PlaybackSession {
    fn default() -> Self {
        Self {
            provider_id: ProviderId::Local,
            account_id: AccountId::local_default(),
            queue_track_ids: Vec::new(),
            current_index: None,
            position_ms: 0,
            autoplay_on_restart: false,
        }
    }
}

impl PlaybackSession {
    /// Normalizes the session for safe persistence and restore.
    ///
    /// Always forces `autoplay_on_restart = false` and clears an out-of-bounds
    /// `current_index`.
    pub fn normalized(mut self) -> Self {
        self.autoplay_on_restart = false;
        if let Some(idx) = self.current_index {
            if idx >= self.queue_track_ids.len() {
                self.current_index = None;
            }
        }
        self
    }
}

fn clamp_finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}
