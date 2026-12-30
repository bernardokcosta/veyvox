//! Keys as Android numbers them.

use smol_str::{SmolStr, ToSmolStr as _};
use winit_core::{
    event::{ElementState, KeyEvent},
    keyboard::{
        self, KeyCode, KeyLocation, ModifiersState, NamedKey, NativeKey, NativeKeyCode, PhysicalKey,
    },
};

/// A key of a keyboard that is plugged in, or one that has no text on that of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) is_down: bool,
    pub(crate) code: i32,
    /// What it writes with the modifiers that are held.
    pub(crate) text: Option<char>,
    /// `KeyEvent.META_…`.
    pub(crate) modifiers: i32,
    pub(crate) is_repeated: bool,
}

/// `KeyEvent.META_…`, for either side of the keyboard.
const SHIFT: i32 = 0x1;
const ALT: i32 = 0x2;
const CONTROL: i32 = 0x1000;
const META: i32 = 0x1_0000;

const FIRST_DIGIT: i32 = 7;
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

const FIRST_LETTER: i32 = 29;
const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const FIRST_OF_F: i32 = 131;
const F: [(KeyCode, NamedKey); 12] = [
    (KeyCode::F1, NamedKey::F1),
    (KeyCode::F2, NamedKey::F2),
    (KeyCode::F3, NamedKey::F3),
    (KeyCode::F4, NamedKey::F4),
    (KeyCode::F5, NamedKey::F5),
    (KeyCode::F6, NamedKey::F6),
    (KeyCode::F7, NamedKey::F7),
    (KeyCode::F8, NamedKey::F8),
    (KeyCode::F9, NamedKey::F9),
    (KeyCode::F10, NamedKey::F10),
    (KeyCode::F11, NamedKey::F11),
    (KeyCode::F12, NamedKey::F12),
];

/// Which modifiers are held.
pub(crate) fn modifiers(state: i32) -> ModifiersState {
    let held = [
        (SHIFT, ModifiersState::SHIFT),
        (ALT, ModifiersState::ALT),
        (CONTROL, ModifiersState::CONTROL),
        (META, ModifiersState::META),
    ];
    held.into_iter()
        .filter(|(bit, _)| state & bit != 0)
        .fold(ModifiersState::empty(), |all, (_, one)| all | one)
}

pub(crate) fn event(key: Key) -> KeyEvent {
    let place = place(key.code);
    let named = named(key.code);
    let written = key.text.map(|letter| letter.to_smolstr());
    let without_modifiers = place.filter(|_| named.is_none()).and_then(plain);
    let logical = match (named, &written) {
        (Some(named), _) => keyboard::Key::Named(named),
        (None, Some(text)) => keyboard::Key::Character(text.clone()),
        // Such as with Control, which writes nothing.
        (None, None) => without_modifiers
            .clone()
            .unwrap_or(keyboard::Key::Unidentified(NativeKey::Android(
                key.code.cast_unsigned(),
            ))),
    };
    let writes = key.is_down && (named.is_some() || written.is_some());
    let text = logical.to_text().map(SmolStr::new).filter(|_| writes);
    KeyEvent {
        state: if key.is_down {
            ElementState::Pressed
        } else {
            ElementState::Released
        },
        physical_key: place.map_or(
            PhysicalKey::Unidentified(NativeKeyCode::Android(key.code.cast_unsigned())),
            PhysicalKey::Code,
        ),
        key_without_modifiers: without_modifiers.unwrap_or_else(|| logical.clone()),
        logical_key: logical,
        location: location(key.code),
        repeat: key.is_repeated,
        text_with_all_modifiers: text.clone(),
        text,
    }
}

/// What a letter or a digit is without anything held.
fn plain(code: KeyCode) -> Option<keyboard::Key> {
    let of = |all: &[KeyCode], first: u8| {
        let index = all.iter().position(|it| *it == code)?;
        let letter = char::from(first + u8::try_from(index).ok()?);
        Some(keyboard::Key::Character(letter.to_smolstr()))
    };
    of(&LETTERS, b'a').or_else(|| of(&DIGITS, b'0'))
}

fn at<T: Copy>(all: &[T], first: i32, code: i32) -> Option<T> {
    let index = usize::try_from(code.checked_sub(first)?).ok()?;
    all.get(index).copied()
}

/// Where a key is, on a keyboard with the usual letters.
fn place(code: i32) -> Option<KeyCode> {
    if let Some(place) = at(&DIGITS, FIRST_DIGIT, code)
        .or_else(|| at(&LETTERS, FIRST_LETTER, code))
        .or_else(|| at(&F, FIRST_OF_F, code).map(|(place, _)| place))
    {
        return Some(place);
    }
    Some(match code {
        19 => KeyCode::ArrowUp,
        20 => KeyCode::ArrowDown,
        21 => KeyCode::ArrowLeft,
        22 => KeyCode::ArrowRight,
        55 => KeyCode::Comma,
        56 => KeyCode::Period,
        57 => KeyCode::AltLeft,
        58 => KeyCode::AltRight,
        59 => KeyCode::ShiftLeft,
        60 => KeyCode::ShiftRight,
        61 => KeyCode::Tab,
        62 => KeyCode::Space,
        66 => KeyCode::Enter,
        67 => KeyCode::Backspace,
        68 => KeyCode::Backquote,
        69 => KeyCode::Minus,
        70 => KeyCode::Equal,
        71 => KeyCode::BracketLeft,
        72 => KeyCode::BracketRight,
        73 => KeyCode::Backslash,
        74 => KeyCode::Semicolon,
        75 => KeyCode::Quote,
        76 => KeyCode::Slash,
        92 => KeyCode::PageUp,
        93 => KeyCode::PageDown,
        111 => KeyCode::Escape,
        112 => KeyCode::Delete,
        113 => KeyCode::ControlLeft,
        114 => KeyCode::ControlRight,
        115 => KeyCode::CapsLock,
        117 => KeyCode::MetaLeft,
        118 => KeyCode::MetaRight,
        122 => KeyCode::Home,
        123 => KeyCode::End,
        124 => KeyCode::Insert,
        160 => KeyCode::NumpadEnter,
        _ => return None,
    })
}

/// What a key does if it writes nothing, or nothing but this.
fn named(code: i32) -> Option<NamedKey> {
    if let Some((_, named)) = at(&F, FIRST_OF_F, code) {
        return Some(named);
    }
    Some(match code {
        // The middle of a remote control means the same.
        23 | 66 | 160 => NamedKey::Enter,
        19 => NamedKey::ArrowUp,
        20 => NamedKey::ArrowDown,
        21 => NamedKey::ArrowLeft,
        22 => NamedKey::ArrowRight,
        57 | 58 => NamedKey::Alt,
        59 | 60 => NamedKey::Shift,
        61 => NamedKey::Tab,
        67 => NamedKey::Backspace,
        92 => NamedKey::PageUp,
        93 => NamedKey::PageDown,
        111 => NamedKey::Escape,
        112 => NamedKey::Delete,
        113 | 114 => NamedKey::Control,
        115 => NamedKey::CapsLock,
        117 | 118 => NamedKey::Meta,
        122 => NamedKey::Home,
        123 => NamedKey::End,
        124 => NamedKey::Insert,
        _ => return None,
    })
}

const fn location(code: i32) -> KeyLocation {
    match code {
        57 | 59 | 113 | 117 => KeyLocation::Left,
        58 | 60 | 114 | 118 => KeyLocation::Right,
        144..=163 => KeyLocation::Numpad,
        _ => KeyLocation::Standard,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: i32 = 29;
    const BACKSPACE: i32 = 67;

    fn pressed(code: i32, text: Option<char>, modifiers: i32) -> KeyEvent {
        event(Key {
            is_down: true,
            code,
            text,
            modifiers,
            is_repeated: false,
        })
    }

    #[test]
    fn a_letter_writes_itself() {
        let key = pressed(A, Some('Ä'), 0);

        assert_eq!(key.text.as_deref(), Some("Ä"));
        assert_eq!(key.logical_key, keyboard::Key::Character("Ä".into()));
        assert_eq!(key.physical_key, PhysicalKey::Code(KeyCode::KeyA));
    }

    #[test]
    fn a_shortcut_says_its_letter_and_writes_nothing() {
        let key = pressed(A, None, CONTROL);

        assert_eq!(key.logical_key, keyboard::Key::Character("a".into()));
        assert_eq!(key.text, None);
        assert_eq!(modifiers(CONTROL), ModifiersState::CONTROL);
    }

    #[test]
    fn a_key_with_a_name_keeps_it() {
        let key = pressed(BACKSPACE, None, 0);

        assert_eq!(key.logical_key, keyboard::Key::Named(NamedKey::Backspace));
    }
}
