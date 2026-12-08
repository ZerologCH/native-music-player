//! Accessibility configuration for ZeroLog Music native desktop UIs.

use nmp_core::UiDensity;
use serde::{Deserialize, Serialize};

use crate::error::SdkError;

/// Minimum supported accessibility UI font scale (`85%`).
pub const MIN_FONT_SCALE: f32 = 0.85;

/// Maximum supported accessibility UI font scale (`200%`).
pub const MAX_FONT_SCALE: f32 = 2.0;

/// Default accessibility UI font scale (`100%`).
pub const DEFAULT_FONT_SCALE: f32 = 1.0;

/// User accessibility preferences integrated with [`crate::SdkConfig`] and
/// [`music_power::ResourceBudget`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityConfig {
    /// UI font scale factor in `0.85..=2.0` (default `1.0`).
    pub font_scale: f32,
    /// Prefer high-contrast foreground/background color tokens.
    pub high_contrast: bool,
    /// Disable UI animations and ambient background tinting when `true`.
    pub reduced_motion: bool,
    /// Always render visible keyboard focus indicators (`true` by default).
    pub keyboard_focus_visible: bool,
    /// Increase row padding and line spacing for improved readability.
    pub readable_spacing: bool,
}

impl Default for AccessibilityConfig {
    fn default() -> Self {
        Self {
            font_scale: DEFAULT_FONT_SCALE,
            high_contrast: false,
            reduced_motion: false,
            keyboard_focus_visible: true,
            readable_spacing: false,
        }
    }
}

impl AccessibilityConfig {
    /// Validates that `font_scale` is finite and within `0.85..=2.0`.
    pub fn validate(&self) -> Result<(), SdkError> {
        if !self.font_scale.is_finite()
            || self.font_scale < MIN_FONT_SCALE
            || self.font_scale > MAX_FONT_SCALE
        {
            return Err(SdkError::InvalidFontScale(self.font_scale));
        }
        Ok(())
    }

    /// Returns a copy with `font_scale` clamped to `0.85..=2.0` (defaulting to `1.0` if non-finite).
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let mut copy = self.clone();
        copy.font_scale = if copy.font_scale.is_finite() {
            copy.font_scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE)
        } else {
            DEFAULT_FONT_SCALE
        };
        copy
    }

    /// Computes recommended [`UiDensity`] based on readable spacing and font scale.
    #[must_use]
    pub fn recommended_ui_density(&self) -> UiDensity {
        if self.readable_spacing || self.font_scale >= 1.15 {
            UiDensity::Comfortable
        } else {
            UiDensity::Compact
        }
    }

    /// Computes scaled row spacing in logical pixels respecting `font_scale` and `readable_spacing`.
    #[must_use]
    pub fn effective_row_spacing_px(&self, base_px: f32) -> f32 {
        let scale = self.sanitized().font_scale;
        let spacing_multiplier = if self.readable_spacing { 1.25 } else { 1.0 };
        base_px.max(0.0) * scale * spacing_multiplier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_font_scale_bounds_strictly() {
        let default = AccessibilityConfig::default();
        assert!(default.validate().is_ok());
        assert!(default.keyboard_focus_visible);
        assert!(!default.reduced_motion);

        let min_ok = AccessibilityConfig {
            font_scale: MIN_FONT_SCALE,
            ..Default::default()
        };
        assert!(min_ok.validate().is_ok());

        let max_ok = AccessibilityConfig {
            font_scale: MAX_FONT_SCALE,
            ..Default::default()
        };
        assert!(max_ok.validate().is_ok());

        for bad in [0.84, 2.01, -1.0, f32::NAN, f32::INFINITY] {
            let cfg = AccessibilityConfig {
                font_scale: bad,
                ..Default::default()
            };
            assert!(matches!(cfg.validate(), Err(SdkError::InvalidFontScale(_))));
            let clean = cfg.sanitized();
            assert!(clean.validate().is_ok());
        }
    }
}
