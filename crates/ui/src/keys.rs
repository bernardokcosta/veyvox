//! Keys that do something in a call, whatever window is in front.

use dioxus::{html::input_data::MouseButton, prelude::*};
use serde::{Deserialize, Serialize};

use crate::texts::Texts;

/// What a key can be for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyAction {
    /// Turns the microphone off, or on again.
    ToggleMute,
    /// Turns everything off that others say, or on again.
    ToggleDeafen,
    /// The microphone is on for as long as the key is down.
    PushToTalk,
    /// Turns the camera on or off.
    ToggleCamera,
    /// Begins or ends showing the screen.
    ToggleScreenShare,
    /// Leaves the call.
    Disconnect,
}

impl KeyAction {
    /// In the order of the settings.
    pub const ALL: [Self; 6] = [
        Self::ToggleMute,
        Self::ToggleDeafen,
        Self::PushToTalk,
        Self::ToggleCamera,
        Self::ToggleScreenShare,
        Self::Disconnect,
    ];

    /// The key of its name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::ToggleMute => "settings:keybinds.action.toggleMute",
            Self::ToggleDeafen => "settings:keybinds.action.toggleDeafen",
            Self::PushToTalk => "settings:keybinds.action.pushToTalk",
            Self::ToggleCamera => "settings:keybinds.action.toggleCamera",
            Self::ToggleScreenShare => "settings:keybinds.action.toggleScreenShare",
            Self::Disconnect => "settings:keybinds.action.disconnect",
        }
    }
}

/// Keys that are held down together, and maybe a button of the mouse, for one thing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keybind {
    /// What they are for.
    pub action: KeyAction,
    /// The keys, by their place on the keyboard as the web names it, such as `ControlLeft`
    /// and `KeyM`. In alphabetical order.
    pub keys: Vec<String>,
    /// A button of the mouse: 3 is the wheel, 4 and 5 are on the side.
    pub button: Option<u8>,
    /// How it reads. In the language of when it was chosen, and with the letters that were
    /// on the keys then.
    pub label: String,
}

impl Keybind {
    fn is_pressed_like(&self, other: &Self) -> bool {
        self.keys == other.keys && self.button == other.button
    }
}

/// Puts one in place of the one for the same thing, and of one with the same keys.
pub(crate) fn bind(keybinds: &mut Vec<Keybind>, new: Keybind) {
    keybinds.retain(|old| old.action != new.action && !old.is_pressed_like(&new));
    keybinds.push(new);
}

/// What the same keys are for already, if it is something else.
pub(crate) fn conflict(keybinds: &[Keybind], new: &Keybind) -> Option<KeyAction> {
    keybinds
        .iter()
        .find(|old| old.action != new.action && old.is_pressed_like(new))
        .map(|old| old.action)
}

/// Whether a key does nothing without others.
fn is_modifier(key: &str) -> bool {
    ["Shift", "Control", "Alt", "Meta"]
        .iter()
        .any(|modifier| key.starts_with(modifier))
}

/// What has been pressed since somebody began to choose keys.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Recording {
    /// Which, and how they read, in the order of the presses.
    keys: Vec<(String, String)>,
    button: Option<(u8, String)>,
}

impl Recording {
    pub(crate) fn press(&mut self, key: String, label: String) {
        if self.keys.iter().all(|(pressed, _)| *pressed != key) {
            self.keys.push((key, label));
        }
    }

    pub(crate) fn click(&mut self, button: u8, label: String) {
        self.button = Some((button, label));
    }

    /// How it reads so far.
    pub(crate) fn label(&self) -> String {
        let keys = self.keys.iter().map(|(_, label)| label);
        let button = self.button.iter().map(|(_, label)| label);
        keys.chain(button).cloned().collect::<Vec<_>>().join(" + ")
    }

    /// What was chosen. Nothing if it is only keys such as Shift, which are held for many
    /// other things.
    pub(crate) fn finish(&self, action: KeyAction) -> Option<Keybind> {
        let is_enough = self.button.is_some() || self.keys.iter().any(|(key, _)| !is_modifier(key));
        if !is_enough {
            return None;
        }

        let mut keys: Vec<String> = self.keys.iter().map(|(key, _)| key.clone()).collect();
        keys.sort_unstable();
        Some(Keybind {
            action,
            keys,
            button: self.button.as_ref().map(|(button, _)| *button),
            label: self.label(),
        })
    }
}

/// How a key reads: `code` is its place, and `key` what it writes.
pub(crate) fn key_label(texts: Texts, code: &str, key: &Key) -> String {
    let is_mac = cfg!(target_os = "macos");
    let name = match code {
        _ if code.starts_with("Shift") => Some("shift"),
        _ if code.starts_with("Control") => Some("ctrl"),
        _ if code.starts_with("Alt") => Some(if is_mac { "option" } else { "alt" }),
        _ if code.starts_with("Meta") => Some(if is_mac { "cmd" } else { "win" }),
        "Space" => Some("space"),
        _ => None,
    };
    if let Some(name) = name {
        return texts.get(&format!("settings:keybinds.key.{name}"));
    }
    plain_label(code, key)
}

/// The same for keys that read alike in every language.
fn plain_label(code: &str, key: &Key) -> String {
    let place = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"));
    match (place, key) {
        (Some(place), _) => place.to_owned(),
        (None, Key::Character(text)) => text.to_uppercase(),
        (None, key) => key.to_string(),
    }
}

/// The number of a button of the mouse that can be chosen. The two that every click uses
/// cannot.
pub(crate) const fn button_number(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Auxiliary => Some(3),
        MouseButton::Fourth => Some(4),
        MouseButton::Fifth => Some(5),
        _ => None,
    }
}

/// How a button of the mouse reads.
pub(crate) fn button_label(texts: Texts, button: u8) -> String {
    match button {
        3 => texts.get("settings:keybinds.key.middleClick"),
        4 => texts.get("settings:keybinds.key.mouse4"),
        _ => texts.get("settings:keybinds.key.mouse5"),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn pressed(keys: &[&str]) -> Recording {
        let mut recording = Recording::default();
        for key in keys {
            recording.press((*key).to_owned(), key.to_lowercase());
        }
        recording
    }

    #[test]
    fn keys_are_the_same_in_whatever_order_they_were_pressed() {
        let one = pressed(&["ControlLeft", "KeyM"]).finish(KeyAction::ToggleMute);
        let other = pressed(&["KeyM", "ControlLeft"]).finish(KeyAction::ToggleMute);

        assert_eq!(one.unwrap().keys, other.unwrap().keys);
    }

    #[test]
    fn a_key_that_repeats_counts_once() {
        let recording = pressed(&["ControlLeft", "KeyM", "KeyM"]);
        assert_eq!(recording.label(), "controlleft + keym");
    }

    #[test]
    fn modifiers_need_another_key_or_a_button() {
        let mut recording = pressed(&["ShiftLeft", "AltRight"]);
        assert_eq!(recording.finish(KeyAction::Disconnect), None);

        recording.click(4, "side".to_owned());
        let keybind = recording.finish(KeyAction::Disconnect).unwrap();
        assert_eq!(keybind.button, Some(4));
        assert_eq!(keybind.label, "shiftleft + altright + side");
    }

    #[test]
    fn the_same_keys_are_for_one_thing_only() {
        let mute = pressed(&["KeyM"]).finish(KeyAction::ToggleMute).unwrap();
        let deafen = pressed(&["KeyM"]).finish(KeyAction::ToggleDeafen).unwrap();
        let mut keybinds = vec![mute.clone()];

        assert_eq!(conflict(&keybinds, &mute), None);
        assert_eq!(conflict(&keybinds, &deafen), Some(KeyAction::ToggleMute));

        bind(&mut keybinds, deafen.clone());
        assert_eq!(keybinds, [deafen]);
    }

    #[test]
    fn new_keys_replace_the_old_ones_for_the_same_thing() {
        let old = pressed(&["KeyM"]).finish(KeyAction::ToggleMute).unwrap();
        let new = pressed(&["KeyN"]).finish(KeyAction::ToggleMute).unwrap();
        let mut keybinds = vec![old];

        bind(&mut keybinds, new.clone());

        assert_eq!(keybinds, [new]);
    }

    #[rstest]
    #[case("KeyZ", Key::Character("y".to_owned()), "Z")]
    #[case("Digit4", Key::Character("$".to_owned()), "4")]
    #[case("Comma", Key::Character("ç".to_owned()), "Ç")]
    #[case("F5", Key::Named(NamedKey::F5), "F5")]
    fn a_key_reads_as_what_is_on_it(#[case] code: &str, #[case] key: Key, #[case] label: &str) {
        assert_eq!(plain_label(code, &key), label);
    }

    #[test]
    fn the_buttons_of_every_click_cannot_be_chosen() {
        assert_eq!(button_number(MouseButton::Primary), None);
        assert_eq!(button_number(MouseButton::Secondary), None);
        assert_eq!(button_number(MouseButton::Auxiliary), Some(3));
    }
}
