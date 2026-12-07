//! Opt-in system tray configuration and actions.
//!
//! Per the ZeroLog Native Music Player specification, system tray integration is
//! strictly **opt-in**: [`TrayConfig::default()`] disables both the tray icon
//! and minimize-to-tray behavior.

use serde::{Deserialize, Serialize};

/// Configuration for optional desktop system tray integration.
///
/// Both fields default to `false` (opt-in only).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrayConfig {
    /// Whether the system tray icon is enabled at all (defaults to `false`).
    pub enabled: bool,
    /// Whether closing/minimizing the main window hides it to the tray instead
    /// of exiting or keeping it in the taskbar (defaults to `false`). Only
    /// takes effect when [`Self::enabled`] is `true`.
    pub minimize_to_tray: bool,
}

impl TrayConfig {
    /// Returns `true` only if both the tray icon and minimize-to-tray are opted into.
    pub fn should_minimize_to_tray(&self) -> bool {
        self.enabled && self.minimize_to_tray
    }
}

/// Actions triggered from the desktop system tray menu or icon activation.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrayAction {
    /// Restore and focus the main application window.
    ShowWindow,
    /// Toggle between playing and paused states.
    TogglePlayPause,
    /// Advance to the next track in the queue.
    NextTrack,
    /// Return to the previous track in the queue.
    PreviousTrack,
    /// Exit the application cleanly.
    Quit,
}

impl TrayAction {
    /// Human-readable menu label for the tray action.
    pub fn label(&self) -> &'static str {
        match self {
            Self::ShowWindow => "Show Window",
            Self::TogglePlayPause => "Play / Pause",
            Self::NextTrack => "Next Track",
            Self::PreviousTrack => "Previous Track",
            Self::Quit => "Quit",
        }
    }

    /// Standard ordered menu entries for the system tray context menu.
    pub fn default_menu_actions() -> &'static [TrayAction] {
        &[
            Self::ShowWindow,
            Self::TogglePlayPause,
            Self::NextTrack,
            Self::PreviousTrack,
            Self::Quit,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_config_defaults_are_opt_in_disabled() {
        let cfg = TrayConfig::default();
        assert!(!cfg.enabled);
        assert!(!cfg.minimize_to_tray);
        assert!(!cfg.should_minimize_to_tray());
    }

    #[test]
    fn minimize_to_tray_requires_tray_enabled() {
        let disabled_tray = TrayConfig {
            enabled: false,
            minimize_to_tray: true,
        };
        assert!(!disabled_tray.should_minimize_to_tray());

        let enabled_only = TrayConfig {
            enabled: true,
            minimize_to_tray: false,
        };
        assert!(!enabled_only.should_minimize_to_tray());

        let both_enabled = TrayConfig {
            enabled: true,
            minimize_to_tray: true,
        };
        assert!(both_enabled.should_minimize_to_tray());
    }

    #[test]
    fn tray_actions_have_non_empty_labels_and_full_menu() {
        let menu = TrayAction::default_menu_actions();
        assert_eq!(menu.len(), 5);
        assert_eq!(menu[0], TrayAction::ShowWindow);
        assert_eq!(menu[4], TrayAction::Quit);
        for action in menu {
            assert!(!action.label().is_empty());
        }
    }
}
