//! Whether this program may look at the screen by itself.

use std::env;

use crate::Picker;

/// Who picks what is captured. Wayland shows a program only what somebody chose in a window of
/// the system.
pub(crate) fn picks_source() -> Picker {
    picker(|name| env::var(name).ok().filter(|value| !value.is_empty()))
}

fn picker(variable: impl Fn(&str) -> Option<String>) -> Picker {
    let kind = variable("XDG_SESSION_TYPE").map(|kind| kind.to_ascii_lowercase());
    let is_wayland = match kind.as_deref() {
        Some("wayland") => true,
        Some("x11") => false,
        // Whoever starts it by hand may not say what kind it is.
        _ => variable("WAYLAND_DISPLAY").is_some(),
    };
    if is_wayland {
        Picker::System
    } else {
        Picker::App
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::wayland(&[("XDG_SESSION_TYPE", "Wayland")], Picker::System)]
    #[case::x11(&[("XDG_SESSION_TYPE", "x11"), ("WAYLAND_DISPLAY", "wayland-0")], Picker::App)]
    #[case::not_said(&[("XDG_SESSION_TYPE", "tty"), ("WAYLAND_DISPLAY", "wayland-0")], Picker::System)]
    #[case::nothing(&[], Picker::App)]
    fn on_wayland_the_system_asks(#[case] variables: &[(&str, &str)], #[case] expected: Picker) {
        let found = picker(|name| {
            let of = variables.iter().find(|(of, _)| *of == name);
            of.map(|(_, value)| (*value).to_owned())
        });

        assert_eq!(found, expected);
    }
}
