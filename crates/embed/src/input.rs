//! What somebody does with a page, as CEF takes it.

use std::ffi::c_int;

use cef::{
    BrowserHost, ImplBrowserHost as _, KeyEventType, KeyboardInputEvent, MouseButtonType,
    MouseInputEvent, MouseInputEventType, PointerType, Range, WheelInputEvent,
};
use veyvox_pages::engine::{Button, Held, Input, Spot};

use crate::keys::{CODES, NAMES};

/// The flags of `cef_event_flags_t`.
const SHIFT: u32 = 1 << 1;
const CONTROL: u32 = 1 << 2;
const ALT: u32 = 1 << 3;
const LEFT_BUTTON: u32 = 1 << 4;
const MIDDLE_BUTTON: u32 = 1 << 5;
const RIGHT_BUTTON: u32 = 1 << 6;
const COMMAND: u32 = 1 << 7;
const KEYPAD: u32 = 1 << 9;
const ON_THE_LEFT: u32 = 1 << 10;
const ON_THE_RIGHT: u32 = 1 << 11;
const REPEAT: u32 = 1 << 13;

/// What marks a key by what it writes, and a dead one.
const WRITES: u32 = 1 << 22;
const DEAD: u32 = (1 << 22) | (1 << 21);
/// The accent of a dead key whose own is not known.
const SOME_ACCENT: u32 = 0x0301;
/// The number Blink has for the mouse.
const MOUSE: i32 = i32::MAX;
/// What one event can carry, in UTF-16 units: a zero has to follow.
const TEXT: usize = 3;
/// Pixels of one step of a wheel, as Chromium has it.
const STEP: f32 = 120.0;

/// What is written takes the place of nothing but what is marked.
const NOTHING: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

/// Where the mouse is and what it holds. It is asked for with every event.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Mouse {
    at: Spot,
    held: Held,
}

impl Mouse {
    /// Hands on what somebody did. `None` for what is no matter of the mouse or the keys.
    pub(crate) fn hand_on(&mut self, host: &BrowserHost, input: Input) {
        match input {
            Input::Move(at, held) => {
                *self = Self { at, held };
                host.send_mouse_event(Some(&self.event(MouseInputEventType::MOVE)));
            }
            Input::Leave => {
                host.send_mouse_event(Some(&self.event(MouseInputEventType::LEAVE)));
            }
            Input::Turn(by) => host.send_mouse_event(Some(&self.turn(by))),
            Input::Button {
                at,
                button,
                is_down,
                count,
                held,
            } => {
                let (name, flag) = match button {
                    Button::Left => (MouseButtonType::LEFT, Held::LEFT),
                    Button::Middle => (MouseButtonType::MIDDLE, Held::MIDDLE),
                    Button::Right => (MouseButtonType::RIGHT, Held::RIGHT),
                };
                *self = Self {
                    at,
                    held: held.and(flag, is_down),
                };
                let kind = if is_down {
                    MouseInputEventType::DOWN
                } else {
                    MouseInputEventType::UP
                };
                host.send_mouse_event(Some(&MouseInputEvent {
                    button: name,
                    click_count: count.into(),
                    ..self.event(kind)
                }));
            }
            Input::Wheel { at, by, held } => {
                *self = Self { at, held };
                host.send_wheel_event(Some(&self.wheel(by)));
            }
            Input::Key {
                code,
                key,
                text,
                is_down,
                is_repeat,
                held,
            } => {
                let key = Key {
                    code: &code,
                    name: &key,
                    flags: flags(held) | place(&code) | if is_repeat { REPEAT } else { 0 },
                };
                if !is_down {
                    host.send_keyboard_event(Some(&key.event(KeyEventType::KEYUP, &[])));
                    return;
                }
                let units: Vec<u16> = text.unwrap_or_default().encode_utf16().collect();
                let first = units.get(..units.len().min(TEXT)).unwrap_or_default();
                host.send_keyboard_event(Some(&key.event(KeyEventType::RAWKEYDOWN, first)));
                for part in units.chunks(TEXT) {
                    host.send_keyboard_event(Some(&key.event(KeyEventType::CHAR, part)));
                }
            }
            Input::Write(text) => {
                host.ime_commit_text(Some(&text.as_str().into()), Some(&NOTHING), 0);
            }
            Input::Focus(is_focused) => host.set_focus(is_focused.into()),
            // Nothing is made anew: the app says itself how large it is now.
            Input::Shrink => host.exit_fullscreen(1),
            // It is no matter of CEF, see `pages`.
            Input::Release => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "places on a screen are small"
    )]
    fn event(self, kind: MouseInputEventType) -> MouseInputEvent {
        let (x, y) = (self.at.x as f32, self.at.y as f32);
        let button = [
            (Held::LEFT, MouseButtonType::LEFT),
            (Held::RIGHT, MouseButtonType::RIGHT),
            (Held::MIDDLE, MouseButtonType::MIDDLE),
        ]
        .into_iter()
        .find(|(flag, _)| self.held.has(*flag));
        MouseInputEvent {
            type_: kind,
            modifiers: flags(self.held),
            x,
            y,
            screen_x: x,
            screen_y: y,
            button: button.map_or(MouseButtonType::NONE, |(_, button)| button),
            pointer_type: PointerType::MOUSE,
            pointer_id: MOUSE,
            pressure: 0.0,
            device_id: -1,
            ..MouseInputEvent::default()
        }
    }

    /// The mouse moves although it stays where it is.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "nobody moves a mouse that far"
    )]
    fn turn(self, by: Spot) -> MouseInputEvent {
        MouseInputEvent {
            movement_x: by.x.round() as i32,
            movement_y: by.y.round() as i32,
            is_raw_movement_event: 1,
            ..self.event(MouseInputEventType::MOVE)
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "places on a screen are small"
    )]
    fn wheel(self, by: Spot) -> WheelInputEvent {
        // CEF counts to the upper left.
        let (delta_x, delta_y) = (-by.x as f32, -by.y as f32);
        let (x, y) = (self.at.x as f32, self.at.y as f32);
        WheelInputEvent {
            modifiers: flags(self.held),
            x,
            y,
            screen_x: x,
            screen_y: y,
            delta_x,
            delta_y,
            wheel_ticks_x: delta_x / STEP,
            wheel_ticks_y: delta_y / STEP,
            ..WheelInputEvent::default()
        }
    }
}

fn flags(held: Held) -> u32 {
    [
        (Held::SHIFT, SHIFT),
        (Held::CONTROL, CONTROL),
        (Held::ALT, ALT),
        (Held::META, COMMAND),
        (Held::LEFT, LEFT_BUTTON),
        (Held::MIDDLE, MIDDLE_BUTTON),
        (Held::RIGHT, RIGHT_BUTTON),
    ]
    .into_iter()
    .filter(|(it, _)| held.has(*it))
    .fold(0, |flags, (_, flag)| flags | flag)
}

/// On which side of a keyboard a key is of which there are several.
fn place(code: &str) -> u32 {
    if code.starts_with("Numpad") {
        return KEYPAD;
    }
    let is_double = ["Shift", "Control", "Alt", "Meta"]
        .iter()
        .any(|name| code.starts_with(name));
    match code {
        _ if is_double && code.ends_with("Left") => ON_THE_LEFT,
        _ if is_double && code.ends_with("Right") => ON_THE_RIGHT,
        _ => 0,
    }
}

/// A key, by its names in `KeyboardEvent`.
struct Key<'a> {
    code: &'a str,
    name: &'a str,
    flags: u32,
}

impl Key<'_> {
    fn event(&self, kind: KeyEventType, text: &[u16]) -> KeyboardInputEvent {
        let mut units = [0; TEXT + 1];
        for (to, from) in units.iter_mut().zip(text) {
            *to = *from;
        }
        KeyboardInputEvent {
            type_: kind,
            modifiers: self.flags,
            dom_code: number(&CODES, self.code),
            dom_key: meaning(self.name),
            windows_key_code: old_number(self.code, self.name),
            text: units,
            unmodified_text: units,
            ..KeyboardInputEvent::default()
        }
    }
}

fn number(table: &[(&str, u32)], name: &str) -> u32 {
    table
        .binary_search_by_key(&name, |(name, _)| *name)
        .map_or(0, |at| table[at].1)
}

/// What a key means, as Chromium has it.
fn meaning(key: &str) -> u32 {
    let mut letters = key.chars();
    match (letters.next(), letters.next()) {
        (Some(letter), None) => WRITES | u32::from(letter),
        _ if key == "Dead" => DEAD | SOME_ACCENT,
        _ => number(&NAMES, key),
    }
}

/// `KeyboardEvent.keyCode`, which many games still read: the number Windows has for a key.
fn old_number(code: &str, key: &str) -> c_int {
    let mut letters = key.bytes();
    let is_on_keypad = code.starts_with("Numpad");
    if let (Some(letter), None) = (letters.next(), letters.next())
        && (letter.is_ascii_alphabetic() || (letter.is_ascii_digit() && !is_on_keypad))
    {
        return letter.to_ascii_uppercase().into();
    }
    if let Some(letter) = code.strip_prefix("Key").or(code.strip_prefix("Digit"))
        && let [letter] = letter.as_bytes()
    {
        return (*letter).into();
    }
    if let Some(number) = key
        .strip_prefix('F')
        .and_then(|it| it.parse::<c_int>().ok())
    {
        return 0x6f + number;
    }
    match key {
        "Backspace" => 0x08,
        "Tab" => 0x09,
        "Clear" => 0x0c,
        "Enter" => 0x0d,
        "Shift" => 0x10,
        "Control" => 0x11,
        "Alt" | "AltGraph" => 0x12,
        "Pause" => 0x13,
        "CapsLock" => 0x14,
        "Escape" => 0x1b,
        " " => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "ArrowLeft" => 0x25,
        "ArrowUp" => 0x26,
        "ArrowRight" => 0x27,
        "ArrowDown" => 0x28,
        "PrintScreen" => 0x2c,
        "Insert" => 0x2d,
        "Delete" => 0x2e,
        "Meta" if code == "MetaRight" => 0x5c,
        "Meta" => 0x5b,
        "ContextMenu" => 0x5d,
        "NumLock" => 0x90,
        "ScrollLock" => 0x91,
        _ => old_number_of_place(code),
    }
}

/// The same for keys that write something else on every keyboard: what they are on one of
/// the United States.
fn old_number_of_place(code: &str) -> c_int {
    if let Some(digit) = code
        .strip_prefix("Numpad")
        .and_then(|it| it.parse::<c_int>().ok())
    {
        return 0x60 + digit;
    }
    match code {
        "NumpadMultiply" => 0x6a,
        "NumpadAdd" => 0x6b,
        "NumpadSubtract" => 0x6d,
        "NumpadDecimal" => 0x6e,
        "NumpadDivide" => 0x6f,
        "Semicolon" => 0xba,
        "Equal" => 0xbb,
        "Comma" => 0xbc,
        "Minus" => 0xbd,
        "Period" => 0xbe,
        "Slash" => 0xbf,
        "Backquote" => 0xc0,
        "BracketLeft" => 0xdb,
        "Backslash" => 0xdc,
        "BracketRight" => 0xdd,
        "Quote" => 0xde,
        "IntlBackslash" => 0xe2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn is_sorted(table: &[(&str, u32)]) -> bool {
        table.is_sorted_by(|one, other| one.0 < other.0)
    }

    #[test]
    fn keys_are_found() {
        assert!(is_sorted(&CODES) && is_sorted(&NAMES));
        assert_eq!(number(&CODES, "KeyA"), 0x07_0004);
        assert_eq!(number(&CODES, "ArrowUp"), 0x07_0052);
        assert_eq!(number(&CODES, "Nothing"), 0);
    }

    #[rstest]
    #[case("a", (1 << 22) | 0x61)]
    #[case("ç", (1 << 22) | 0xe7)]
    #[case("Enter", (1 << 22) | 0x0d)]
    #[case("ArrowUp", (1 << 21) | 0x0304)]
    #[case("Unheard", 0)]
    fn a_key_means_what_it_writes_or_what_it_is_called(#[case] key: &str, #[case] expected: u32) {
        assert_eq!(meaning(key), expected);
    }

    #[rstest]
    #[case("KeyQ", "a", 0x41)]
    #[case("KeyA", "ф", 0x41)]
    #[case("Digit1", "!", 0x31)]
    #[case("Digit1", "&", 0x31)]
    #[case("Numpad5", "5", 0x65)]
    #[case("Numpad8", "ArrowUp", 0x26)]
    #[case("NumpadDivide", "/", 0x6f)]
    #[case("Slash", "/", 0xbf)]
    #[case("F11", "F11", 0x7a)]
    #[case("KeyF", "F", 0x46)]
    #[case("Space", " ", 0x20)]
    #[case("MetaRight", "Meta", 0x5c)]
    fn old_games_get_the_number_they_know(
        #[case] code: &str,
        #[case] key: &str,
        #[case] expected: c_int,
    ) {
        assert_eq!(old_number(code, key), expected);
    }

    #[test]
    fn a_key_says_on_which_side_it_is() {
        assert_eq!(place("ShiftLeft"), ON_THE_LEFT);
        assert_eq!(place("MetaRight"), ON_THE_RIGHT);
        assert_eq!(place("ArrowLeft"), 0);
        assert_eq!(place("NumpadEnter"), KEYPAD);
    }

    #[test]
    fn a_mouse_that_the_page_has_turns_without_going_anywhere() {
        let mouse = Mouse {
            at: Spot { x: 10.0, y: 20.0 },
            held: Held::LEFT,
        };
        let event = mouse.turn(Spot { x: -3.0, y: 4.4 });
        assert!((event.x - 10.0).abs() < f32::EPSILON);
        assert_eq!((event.movement_x, event.movement_y), (-3, 4));
        assert_eq!(event.is_raw_movement_event, 1);
        assert_eq!(event.button, MouseButtonType::LEFT);
    }

    #[test]
    fn a_wheel_counts_the_other_way_around() {
        let event = Mouse::default().wheel(Spot { x: 0.0, y: 240.0 });
        assert!((event.delta_y + 240.0).abs() < f32::EPSILON);
        assert!((event.wheel_ticks_y + 2.0).abs() < f32::EPSILON);
    }
}
