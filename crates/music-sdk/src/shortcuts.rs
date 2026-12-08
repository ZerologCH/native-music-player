//! Configurable keyboard shortcut registry with deterministic conflict detection.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::SdkError;

/// Modifier keys associated with a [`KeyBinding`].
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Modifiers {
    /// Control key (`Ctrl`).
    pub ctrl: bool,
    /// Alt / Option key (`Alt`).
    pub alt: bool,
    /// Shift key (`Shift`).
    pub shift: bool,
    /// Meta / Command / Super key (`Meta`).
    pub meta: bool,
}

impl Modifiers {
    /// No modifier keys pressed.
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };

    /// `Ctrl` modifier only.
    pub const CTRL: Self = Self {
        ctrl: true,
        alt: false,
        shift: false,
        meta: false,
    };

    /// `Alt` modifier only.
    pub const ALT: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        meta: false,
    };

    /// `Shift` modifier only.
    pub const SHIFT: Self = Self {
        ctrl: false,
        alt: false,
        shift: true,
        meta: false,
    };

    /// `Ctrl+Shift` modifiers combined.
    pub const CTRL_SHIFT: Self = Self {
        ctrl: true,
        alt: false,
        shift: true,
        meta: false,
    };
}

/// Logical key identifier for desktop keyboard shortcuts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum KeyCode {
    /// Spacebar.
    Space,
    /// Enter / Return key.
    Enter,
    /// Escape key.
    Escape,
    /// Tab key.
    Tab,
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Plus / Equals key.
    Plus,
    /// Minus / Hyphen key.
    Minus,
    /// Forward slash key (`/`).
    Slash,
    /// Comma key (`,`).
    Comma,
    /// Period key (`.`).
    Period,
    /// Function key (`F1` through `F12`).
    Function(u8),
    /// Printable character key (normalized to ASCII uppercase during conflict checks).
    Char(char),
    /// Dedicated hardware media Play/Pause key.
    MediaPlayPause,
    /// Dedicated hardware media Next Track key.
    MediaNext,
    /// Dedicated hardware media Previous Track key.
    MediaPrevious,
    /// Dedicated hardware media Stop key.
    MediaStop,
}

impl KeyCode {
    /// Constructs a normalized character [`KeyCode`] (ASCII letters are uppercased).
    #[must_use]
    pub const fn char(c: char) -> Self {
        Self::Char(c.to_ascii_uppercase())
    }

    /// Returns a normalized copy of this key code.
    #[must_use]
    pub fn normalized(&self) -> Self {
        match self {
            Self::Char(c) => Self::Char(c.to_ascii_uppercase()),
            Self::Function(n) => Self::Function((*n).clamp(1, 24)),
            other => other.clone(),
        }
    }
}

impl fmt::Display for KeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Space => f.write_str("Space"),
            Self::Enter => f.write_str("Enter"),
            Self::Escape => f.write_str("Escape"),
            Self::Tab => f.write_str("Tab"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::PageUp => f.write_str("PageUp"),
            Self::PageDown => f.write_str("PageDown"),
            Self::Plus => f.write_str("Plus"),
            Self::Minus => f.write_str("Minus"),
            Self::Slash => f.write_str("Slash"),
            Self::Comma => f.write_str("Comma"),
            Self::Period => f.write_str("Period"),
            Self::Function(n) => write!(f, "F{n}"),
            Self::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            Self::MediaPlayPause => f.write_str("MediaPlayPause"),
            Self::MediaNext => f.write_str("MediaNext"),
            Self::MediaPrevious => f.write_str("MediaPrevious"),
            Self::MediaStop => f.write_str("MediaStop"),
        }
    }
}

/// Combination of modifier flags and a [`KeyCode`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KeyBinding {
    /// Active modifier keys.
    pub modifiers: Modifiers,
    /// Primary key code.
    pub key: KeyCode,
}

impl KeyBinding {
    /// Constructs a normalized [`KeyBinding`].
    #[must_use]
    pub fn new(modifiers: Modifiers, key: KeyCode) -> Self {
        Self {
            modifiers,
            key: key.normalized(),
        }
    }

    /// Convenience constructor for a key with no modifiers.
    #[must_use]
    pub fn plain(key: KeyCode) -> Self {
        Self::new(Modifiers::NONE, key)
    }

    /// Convenience constructor for `Ctrl + key`.
    #[must_use]
    pub fn ctrl(key: KeyCode) -> Self {
        Self::new(Modifiers::CTRL, key)
    }

    /// Convenience constructor for `Ctrl + Shift + key`.
    #[must_use]
    pub fn ctrl_shift(key: KeyCode) -> Self {
        Self::new(Modifiers::CTRL_SHIFT, key)
    }

    /// Returns a normalized copy of this key binding.
    #[must_use]
    pub fn normalized(&self) -> Self {
        Self {
            modifiers: self.modifiers,
            key: self.key.normalized(),
        }
    }
}

impl fmt::Display for KeyBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.modifiers.alt {
            f.write_str("Alt+")?;
        }
        if self.modifiers.shift {
            f.write_str("Shift+")?;
        }
        if self.modifiers.meta {
            f.write_str("Meta+")?;
        }
        write!(f, "{}", self.key)
    }
}

/// Provider-neutral desktop player actions bindable in [`ShortcutRegistry`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ShortcutAction {
    /// Toggle play/pause on the active local or native queue.
    PlayPause,
    /// Stop playback completely.
    Stop,
    /// Advance to the next queued track.
    NextTrack,
    /// Return to the previous track.
    PreviousTrack,
    /// Seek forward within the current track.
    SeekForward,
    /// Seek backward within the current track.
    SeekBackward,
    /// Increase playback volume.
    VolumeUp,
    /// Decrease playback volume.
    VolumeDown,
    /// Toggle audio mute.
    ToggleMute,
    /// Move keyboard focus to the local library search input.
    FocusSearch,
    /// Show or hide the playback queue sidebar.
    ToggleQueue,
    /// Toggle queue shuffle.
    ToggleShuffle,
    /// Cycle repeat mode (`Off` -> `All` -> `One`).
    CycleRepeat,
    /// Toggle the strictly local opt-in performance HUD.
    TogglePerfHud,
    /// Undo the latest user playlist metadata edit.
    UndoPlaylistEdit,
    /// Redo a previously undone playlist metadata edit.
    RedoPlaylistEdit,
    /// Increase accessibility UI font scale.
    IncreaseFontScale,
    /// Decrease accessibility UI font scale.
    DecreaseFontScale,
    /// Application-defined custom action identifier.
    Custom(String),
}

/// Report describing two distinct [`ShortcutAction`] entries bound to the same [`KeyBinding`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutConflict {
    /// Conflicting normalized key binding.
    pub binding: KeyBinding,
    /// First action bound to `binding`.
    pub existing_action: ShortcutAction,
    /// Second action colliding on `binding`.
    pub conflicting_action: ShortcutAction,
}

/// Configurable, deterministic keyboard shortcut table with strict conflict detection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutRegistry {
    bindings: BTreeMap<ShortcutAction, KeyBinding>,
}

impl Default for ShortcutRegistry {
    fn default() -> Self {
        Self::default_desktop()
    }
}

impl ShortcutRegistry {
    /// Creates an empty [`ShortcutRegistry`] with no bindings.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            bindings: BTreeMap::new(),
        }
    }

    /// Creates the default conflict-free desktop shortcut layout.
    #[must_use]
    pub fn default_desktop() -> Self {
        let mut reg = Self::empty();
        let defaults = [
            (ShortcutAction::PlayPause, KeyBinding::plain(KeyCode::Space)),
            (ShortcutAction::Stop, KeyBinding::plain(KeyCode::MediaStop)),
            (ShortcutAction::NextTrack, KeyBinding::ctrl(KeyCode::Right)),
            (
                ShortcutAction::PreviousTrack,
                KeyBinding::ctrl(KeyCode::Left),
            ),
            (
                ShortcutAction::SeekForward,
                KeyBinding::new(Modifiers::SHIFT, KeyCode::Right),
            ),
            (
                ShortcutAction::SeekBackward,
                KeyBinding::new(Modifiers::SHIFT, KeyCode::Left),
            ),
            (ShortcutAction::VolumeUp, KeyBinding::ctrl(KeyCode::Up)),
            (ShortcutAction::VolumeDown, KeyBinding::ctrl(KeyCode::Down)),
            (
                ShortcutAction::ToggleMute,
                KeyBinding::plain(KeyCode::char('M')),
            ),
            (
                ShortcutAction::FocusSearch,
                KeyBinding::ctrl(KeyCode::char('F')),
            ),
            (
                ShortcutAction::ToggleQueue,
                KeyBinding::ctrl(KeyCode::char('Q')),
            ),
            (
                ShortcutAction::ToggleShuffle,
                KeyBinding::ctrl(KeyCode::char('S')),
            ),
            (
                ShortcutAction::CycleRepeat,
                KeyBinding::ctrl(KeyCode::char('R')),
            ),
            (
                ShortcutAction::TogglePerfHud,
                KeyBinding::plain(KeyCode::Function(12)),
            ),
            (
                ShortcutAction::UndoPlaylistEdit,
                KeyBinding::ctrl(KeyCode::char('Z')),
            ),
            (
                ShortcutAction::RedoPlaylistEdit,
                KeyBinding::ctrl_shift(KeyCode::char('Z')),
            ),
            (
                ShortcutAction::IncreaseFontScale,
                KeyBinding::ctrl(KeyCode::Plus),
            ),
            (
                ShortcutAction::DecreaseFontScale,
                KeyBinding::ctrl(KeyCode::Minus),
            ),
        ];

        for (action, binding) in defaults {
            reg.bindings.insert(action, binding.normalized());
        }
        reg
    }

    /// Binds `action` to `binding`, rejecting any conflict with another action.
    ///
    /// Rebinding the same `action` to its existing binding or to an unused binding succeeds.
    pub fn bind(&mut self, action: ShortcutAction, binding: KeyBinding) -> Result<(), SdkError> {
        let normalized = binding.normalized();
        if let Some((existing_action, _)) = self
            .bindings
            .iter()
            .find(|(existing, bound)| *existing != &action && bound.normalized() == normalized)
        {
            return Err(SdkError::ShortcutConflict {
                binding: normalized,
                existing_action: existing_action.clone(),
                requested_action: action,
            });
        }
        self.bindings.insert(action, normalized);
        Ok(())
    }

    /// Binds `action` to `binding`, explicitly displacing any conflicting action and
    /// returning the displaced action if one existed.
    pub fn rebind_replacing_conflict(
        &mut self,
        action: ShortcutAction,
        binding: KeyBinding,
    ) -> Option<ShortcutAction> {
        let normalized = binding.normalized();
        let displaced = self
            .bindings
            .iter()
            .find(|(existing, bound)| *existing != &action && bound.normalized() == normalized)
            .map(|(existing, _)| existing.clone());

        if let Some(ref old_action) = displaced {
            self.bindings.remove(old_action);
        }
        self.bindings.insert(action, normalized);
        displaced
    }

    /// Removes the key binding for `action`, returning it if present.
    pub fn unbind(&mut self, action: &ShortcutAction) -> Option<KeyBinding> {
        self.bindings.remove(action)
    }

    /// Looks up the [`KeyBinding`] assigned to `action`.
    #[must_use]
    pub fn binding_for(&self, action: &ShortcutAction) -> Option<&KeyBinding> {
        self.bindings.get(action)
    }

    /// Resolves which [`ShortcutAction`] is triggered by `binding` (case-insensitive for ASCII chars).
    #[must_use]
    pub fn lookup_action(&self, binding: &KeyBinding) -> Option<&ShortcutAction> {
        let normalized = binding.normalized();
        self.bindings
            .iter()
            .find(|(_, bound)| bound.normalized() == normalized)
            .map(|(action, _)| action)
    }

    /// Scans the registry and returns all conflicting shortcut pairs deterministically.
    ///
    /// Useful after deserializing user-edited JSON/TOML shortcut tables.
    #[must_use]
    pub fn detect_conflicts(&self) -> Vec<ShortcutConflict> {
        let mut seen: BTreeMap<KeyBinding, ShortcutAction> = BTreeMap::new();
        let mut conflicts = Vec::new();
        for (action, binding) in &self.bindings {
            let normalized = binding.normalized();
            if let Some(existing_action) = seen.get(&normalized) {
                conflicts.push(ShortcutConflict {
                    binding: normalized,
                    existing_action: existing_action.clone(),
                    conflicting_action: action.clone(),
                });
            } else {
                seen.insert(normalized, action.clone());
            }
        }
        conflicts
    }

    /// Validates that the registry contains zero duplicate key bindings.
    pub fn validate(&self) -> Result<(), Vec<ShortcutConflict>> {
        let conflicts = self.detect_conflicts();
        if conflicts.is_empty() {
            Ok(())
        } else {
            Err(conflicts)
        }
    }

    /// Returns an immutable view of all registered action -> key bindings.
    #[must_use]
    pub fn entries(&self) -> &BTreeMap<ShortcutAction, KeyBinding> {
        &self.bindings
    }

    /// Number of currently bound actions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Returns `true` if no shortcuts are bound.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_desktop_shortcuts_are_conflict_free() {
        let reg = ShortcutRegistry::default_desktop();
        assert!(!reg.is_empty());
        assert!(reg.validate().is_ok());
        assert_eq!(
            reg.lookup_action(&KeyBinding::plain(KeyCode::Space)),
            Some(&ShortcutAction::PlayPause)
        );
        // Case-insensitive lookup for ASCII characters: Ctrl+f matches Ctrl+F.
        assert_eq!(
            reg.lookup_action(&KeyBinding::ctrl(KeyCode::Char('f'))),
            Some(&ShortcutAction::FocusSearch)
        );
    }

    #[test]
    fn detects_and_rejects_shortcut_conflicts_including_case_insensitive_keys() {
        let mut reg = ShortcutRegistry::default_desktop();

        // Attempting to bind FocusSearch to Space must fail with ShortcutConflict.
        let err = reg
            .bind(
                ShortcutAction::FocusSearch,
                KeyBinding::plain(KeyCode::Space),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            SdkError::ShortcutConflict {
                existing_action: ShortcutAction::PlayPause,
                requested_action: ShortcutAction::FocusSearch,
                ..
            }
        ));

        // Lowercase 'f' collides with existing Ctrl+F bound to FocusSearch.
        let err = reg
            .bind(
                ShortcutAction::ToggleQueue,
                KeyBinding::ctrl(KeyCode::Char('f')),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            SdkError::ShortcutConflict {
                existing_action: ShortcutAction::FocusSearch,
                requested_action: ShortcutAction::ToggleQueue,
                ..
            }
        ));

        // Rebinding to a free key succeeds.
        reg.bind(
            ShortcutAction::FocusSearch,
            KeyBinding::ctrl(KeyCode::char('K')),
        )
        .expect("free binding succeeds");
        assert_eq!(
            reg.lookup_action(&KeyBinding::ctrl(KeyCode::char('K'))),
            Some(&ShortcutAction::FocusSearch)
        );

        // Explicit conflict replacement displaces the previous action cleanly.
        let displaced = reg.rebind_replacing_conflict(
            ShortcutAction::TogglePerfHud,
            KeyBinding::plain(KeyCode::Space),
        );
        assert_eq!(displaced, Some(ShortcutAction::PlayPause));
        assert!(reg.binding_for(&ShortcutAction::PlayPause).is_none());
        assert!(reg.validate().is_ok());
    }

    #[test]
    fn detects_conflicts_loaded_from_external_serialized_config() {
        let json = r#"{
            "bindings": {
                "PlayPause": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": false }, "key": { "Char": "p" } },
                "FocusSearch": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": false }, "key": { "Char": "P" } }
            }
        }"#;
        let reg: ShortcutRegistry = serde_json::from_str(json).expect("deserialize shortcuts");
        let conflicts = reg.detect_conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].binding, KeyBinding::ctrl(KeyCode::char('P')));
    }
}
