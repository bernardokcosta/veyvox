//! Where the keys are on a keyboard, as the web names them and as each system numbers them.

/// A key by its place, whatever it writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    /// `KeyboardEvent.code` of the web, such as `KeyM`.
    pub code: &'static str,
    /// The scan code of Windows; `0xE000` is set for the keys that came later.
    pub windows: u16,
    /// The number in Linux. X11 adds eight.
    pub linux: u16,
    /// The virtual key code of macOS. Not every key is on a keyboard for it.
    pub mac: Option<u16>,
}

const fn place(code: &'static str, windows: u16, linux: u16, mac: u16) -> Place {
    let mac = Some(mac);
    Place {
        code,
        windows,
        linux,
        mac,
    }
}

const fn not_on_mac(code: &'static str, windows: u16, linux: u16) -> Place {
    Place {
        code,
        windows,
        linux,
        mac: None,
    }
}

/// Every key that can be chosen.
pub const PLACES: &[Place] = &[
    place("KeyA", 0x1E, 30, 0x00),
    place("KeyB", 0x30, 48, 0x0B),
    place("KeyC", 0x2E, 46, 0x08),
    place("KeyD", 0x20, 32, 0x02),
    place("KeyE", 0x12, 18, 0x0E),
    place("KeyF", 0x21, 33, 0x03),
    place("KeyG", 0x22, 34, 0x05),
    place("KeyH", 0x23, 35, 0x04),
    place("KeyI", 0x17, 23, 0x22),
    place("KeyJ", 0x24, 36, 0x26),
    place("KeyK", 0x25, 37, 0x28),
    place("KeyL", 0x26, 38, 0x25),
    place("KeyM", 0x32, 50, 0x2E),
    place("KeyN", 0x31, 49, 0x2D),
    place("KeyO", 0x18, 24, 0x1F),
    place("KeyP", 0x19, 25, 0x23),
    place("KeyQ", 0x10, 16, 0x0C),
    place("KeyR", 0x13, 19, 0x0F),
    place("KeyS", 0x1F, 31, 0x01),
    place("KeyT", 0x14, 20, 0x11),
    place("KeyU", 0x16, 22, 0x20),
    place("KeyV", 0x2F, 47, 0x09),
    place("KeyW", 0x11, 17, 0x0D),
    place("KeyX", 0x2D, 45, 0x07),
    place("KeyY", 0x15, 21, 0x10),
    place("KeyZ", 0x2C, 44, 0x06),
    place("Digit1", 0x02, 2, 0x12),
    place("Digit2", 0x03, 3, 0x13),
    place("Digit3", 0x04, 4, 0x14),
    place("Digit4", 0x05, 5, 0x15),
    place("Digit5", 0x06, 6, 0x17),
    place("Digit6", 0x07, 7, 0x16),
    place("Digit7", 0x08, 8, 0x1A),
    place("Digit8", 0x09, 9, 0x1C),
    place("Digit9", 0x0A, 10, 0x19),
    place("Digit0", 0x0B, 11, 0x1D),
    place("F1", 0x3B, 59, 0x7A),
    place("F2", 0x3C, 60, 0x78),
    place("F3", 0x3D, 61, 0x63),
    place("F4", 0x3E, 62, 0x76),
    place("F5", 0x3F, 63, 0x60),
    place("F6", 0x40, 64, 0x61),
    place("F7", 0x41, 65, 0x62),
    place("F8", 0x42, 66, 0x64),
    place("F9", 0x43, 67, 0x65),
    place("F10", 0x44, 68, 0x6D),
    place("F11", 0x57, 87, 0x67),
    place("F12", 0x58, 88, 0x6F),
    place("F13", 0x64, 183, 0x69),
    place("F14", 0x65, 184, 0x6B),
    place("F15", 0x66, 185, 0x71),
    place("F16", 0x67, 186, 0x6A),
    place("F17", 0x68, 187, 0x40),
    place("F18", 0x69, 188, 0x4F),
    place("F19", 0x6A, 189, 0x50),
    place("F20", 0x6B, 190, 0x5A),
    not_on_mac("F21", 0x6C, 191),
    not_on_mac("F22", 0x6D, 192),
    not_on_mac("F23", 0x6E, 193),
    not_on_mac("F24", 0x76, 194),
    place("ControlLeft", 0x1D, 29, 0x3B),
    place("ControlRight", 0xE01D, 97, 0x3E),
    place("AltLeft", 0x38, 56, 0x3A),
    place("AltRight", 0xE038, 100, 0x3D),
    place("ShiftLeft", 0x2A, 42, 0x38),
    place("ShiftRight", 0x36, 54, 0x3C),
    place("MetaLeft", 0xE05B, 125, 0x37),
    place("MetaRight", 0xE05C, 126, 0x36),
    place("Backspace", 0x0E, 14, 0x33),
    place("Tab", 0x0F, 15, 0x30),
    place("Enter", 0x1C, 28, 0x24),
    place("CapsLock", 0x3A, 58, 0x39),
    place("Escape", 0x01, 1, 0x35),
    place("Space", 0x39, 57, 0x31),
    place("PageUp", 0xE049, 104, 0x74),
    place("PageDown", 0xE051, 109, 0x79),
    place("End", 0xE04F, 107, 0x77),
    place("Home", 0xE047, 102, 0x73),
    place("ArrowLeft", 0xE04B, 105, 0x7B),
    place("ArrowUp", 0xE048, 103, 0x7E),
    place("ArrowRight", 0xE04D, 106, 0x7C),
    place("ArrowDown", 0xE050, 108, 0x7D),
    // On a Mac this key says Help.
    place("Insert", 0xE052, 110, 0x72),
    place("Delete", 0xE053, 111, 0x75),
    place("Semicolon", 0x27, 39, 0x29),
    place("Equal", 0x0D, 13, 0x18),
    place("Comma", 0x33, 51, 0x2B),
    place("Minus", 0x0C, 12, 0x1B),
    place("Period", 0x34, 52, 0x2F),
    place("Slash", 0x35, 53, 0x2C),
    place("Backquote", 0x29, 41, 0x32),
    place("BracketLeft", 0x1A, 26, 0x21),
    place("Backslash", 0x2B, 43, 0x2A),
    place("BracketRight", 0x1B, 27, 0x1E),
    place("Quote", 0x28, 40, 0x27),
    place("IntlBackslash", 0x56, 86, 0x0A),
    place("IntlRo", 0x73, 89, 0x5E),
    place("Numpad0", 0x52, 82, 0x52),
    place("Numpad1", 0x4F, 79, 0x53),
    place("Numpad2", 0x50, 80, 0x54),
    place("Numpad3", 0x51, 81, 0x55),
    place("Numpad4", 0x4B, 75, 0x56),
    place("Numpad5", 0x4C, 76, 0x57),
    place("Numpad6", 0x4D, 77, 0x58),
    place("Numpad7", 0x47, 71, 0x59),
    place("Numpad8", 0x48, 72, 0x5B),
    place("Numpad9", 0x49, 73, 0x5C),
    place("NumpadMultiply", 0x37, 55, 0x43),
    place("NumpadAdd", 0x4E, 78, 0x45),
    place("NumpadSubtract", 0x4A, 74, 0x4E),
    place("NumpadDecimal", 0x53, 83, 0x41),
    place("NumpadDivide", 0xE035, 98, 0x4B),
    place("NumpadEnter", 0xE01C, 96, 0x4C),
    // On a Mac this key says Clear.
    place("NumLock", 0xE045, 69, 0x47),
    not_on_mac("ScrollLock", 0x46, 70),
    not_on_mac("Pause", 0x45, 119),
    not_on_mac("PrintScreen", 0xE037, 99),
    not_on_mac("ContextMenu", 0xE05D, 127),
];

/// The key with this name on the web.
#[must_use]
pub fn named(code: &str) -> Option<&'static Place> {
    PLACES.iter().find(|place| place.code == code)
}

/// The key that a system means.
pub(crate) fn meant(is_it: impl Fn(&Place) -> bool) -> Option<&'static Place> {
    PLACES.iter().find(|place| is_it(place))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_key_has_a_number_of_its_own() {
        let count = PLACES.len();
        let codes: HashSet<_> = PLACES.iter().map(|it| it.code).collect();
        let windows: HashSet<_> = PLACES.iter().map(|it| it.windows).collect();
        let linux: HashSet<_> = PLACES.iter().map(|it| it.linux).collect();
        let mac: Vec<_> = PLACES.iter().filter_map(|it| it.mac).collect();

        assert_eq!(
            (codes.len(), windows.len(), linux.len()),
            (count, count, count)
        );
        assert_eq!(mac.iter().collect::<HashSet<_>>().len(), mac.len());
    }

    #[test]
    fn a_key_is_found_by_its_name() {
        assert_eq!(named("KeyM").map(|it| it.linux), Some(50));
        assert_eq!(named("KeyÇ"), None);
    }
}
