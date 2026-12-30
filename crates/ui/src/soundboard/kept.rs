//! What this device keeps of sounds for one account: keys, favourites, and how loud they are.

use std::collections::{BTreeMap, BTreeSet};

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, SpaceId};

use crate::keys::Keybind;

const USUAL_VOLUME: u16 = 70;

/// Keys that play a sound while the window is in front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "every modifier is held or not"
)]
pub(crate) struct Shortcut {
    /// The place of the key on the keyboard, as the web names it.
    code: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
}

impl Shortcut {
    /// Nothing for keys that do something else in every field and window.
    pub(crate) fn of(event: &KeyboardEvent) -> Option<Self> {
        let is_taken = matches!(
            event.key(),
            Key::Named(
                NamedKey::Control
                    | NamedKey::Shift
                    | NamedKey::Alt
                    | NamedKey::AltGraph
                    | NamedKey::Meta
                    | NamedKey::Escape
                    | NamedKey::Tab
                    | NamedKey::Enter
                    | NamedKey::Backspace
                    | NamedKey::Delete
            )
        );
        let code = event.code();
        if is_taken || code == Code::Unidentified {
            return None;
        }
        let held = event.modifiers();
        Some(Self {
            code: code.to_string(),
            ctrl: held.ctrl(),
            alt: held.alt(),
            shift: held.shift(),
            meta: held.meta(),
        })
    }

    pub(super) fn label(&self) -> String {
        let key = self
            .code
            .strip_prefix("Key")
            .or_else(|| self.code.strip_prefix("Digit"))
            .unwrap_or(&self.code);
        let held = [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Meta"),
        ];
        let held = held.into_iter().filter(|(is_held, _)| *is_held);
        let parts: Vec<&str> = held.map(|(_, name)| name).chain([key]).collect();
        parts.join(" + ")
    }

    /// Whether the same keys do something in a call. They would do both.
    pub(super) fn is_for_calls(&self, keybinds: &[Keybind]) -> bool {
        let is_pressed = |key: &str| {
            key == self.code
                || (self.ctrl && key.starts_with("Control"))
                || (self.alt && key.starts_with("Alt"))
                || (self.shift && key.starts_with("Shift"))
                || (self.meta && key.starts_with("Meta"))
        };
        keybinds.iter().any(|keybind| {
            keybind.button.is_none()
                && !keybind.keys.is_empty()
                && keybind.keys.iter().all(|key| is_pressed(key))
        })
    }
}

/// Sounds are known by their space and id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    shortcuts: BTreeMap<String, Shortcut>,
    favorites: BTreeSet<String>,
    /// In percent.
    volume: u16,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            shortcuts: BTreeMap::new(),
            favorites: BTreeSet::new(),
            volume: USUAL_VOLUME,
        }
    }
}

fn name(space: SpaceId, sound: ItemId) -> String {
    format!("{space}:{sound}")
}

impl Kept {
    pub(super) fn volume(&self) -> u16 {
        self.volume.min(100)
    }

    pub(super) const fn set_volume(&mut self, volume: u16) {
        self.volume = volume;
    }

    pub(super) fn shortcut(&self, space: SpaceId, sound: ItemId) -> Option<&Shortcut> {
        self.shortcuts.get(&name(space, sound))
    }

    pub(super) fn set_shortcut(
        &mut self,
        space: SpaceId,
        sound: ItemId,
        shortcut: Option<Shortcut>,
    ) {
        let name = name(space, sound);
        match shortcut {
            Some(shortcut) => self.shortcuts.insert(name, shortcut),
            None => self.shortcuts.remove(&name),
        };
    }

    pub(super) fn is_favorite(&self, space: SpaceId, sound: ItemId) -> bool {
        self.favorites.contains(&name(space, sound))
    }

    pub(super) fn toggle_favorite(&mut self, space: SpaceId, sound: ItemId) {
        let name = name(space, sound);
        if !self.favorites.remove(&name) {
            self.favorites.insert(name);
        }
    }

    /// The sound is gone for everybody.
    pub(super) fn forget(&mut self, space: SpaceId, sound: ItemId) {
        let name = name(space, sound);
        self.shortcuts.remove(&name);
        self.favorites.remove(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::KeyAction;

    const SPACE: SpaceId = SpaceId::new(10);
    const SOUND: ItemId = ItemId::new(7);

    fn keys(code: &str, ctrl: bool) -> Shortcut {
        Shortcut {
            code: code.to_owned(),
            ctrl,
            alt: false,
            shift: false,
            meta: false,
        }
    }

    fn mute(keys: &[&str]) -> Keybind {
        Keybind {
            action: KeyAction::ToggleMute,
            keys: keys.iter().map(|key| (*key).to_owned()).collect(),
            button: None,
            label: String::new(),
        }
    }

    #[test]
    fn keys_read_as_what_is_on_them() {
        assert_eq!(keys("KeyA", true).label(), "Ctrl + A");
        assert_eq!(keys("Digit4", false).label(), "4");
        assert_eq!(keys("F5", false).label(), "F5");
    }

    #[test]
    fn keys_of_calls_play_no_sound() {
        let binds = [mute(&["ControlLeft", "KeyM"])];

        assert!(keys("KeyM", true).is_for_calls(&binds));
        assert!(!keys("KeyM", false).is_for_calls(&binds));
        assert!(!keys("KeyN", true).is_for_calls(&binds));
        assert!(!keys("KeyN", true).is_for_calls(&[mute(&[])]));
    }

    #[test]
    fn a_sound_that_is_gone_leaves_nothing_behind() {
        let mut kept = Kept::default();
        kept.toggle_favorite(SPACE, SOUND);
        kept.set_shortcut(SPACE, SOUND, Some(keys("KeyA", false)));
        assert!(kept.is_favorite(SPACE, SOUND));

        kept.forget(SPACE, SOUND);

        assert_eq!(kept, Kept::default());
    }

    #[test]
    fn a_favorite_belongs_to_its_space() {
        let mut kept = Kept::default();
        kept.toggle_favorite(SPACE, SOUND);

        assert!(!kept.is_favorite(SpaceId::new(11), SOUND));
        kept.toggle_favorite(SPACE, SOUND);
        assert!(!kept.is_favorite(SPACE, SOUND));
    }
}
