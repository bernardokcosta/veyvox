//! What somebody does with the mouse and the keyboard, as pages are told it.

use dioxus::{
    html::{
        geometry::{WheelDelta, euclid::Point2D},
        input_data::{MouseButton, MouseButtonSet},
    },
    prelude::*,
};
use veyvox_pages::engine::{Button, Held, Input, Spot};

/// How far one step of the wheel moves a page, as in browsers on Windows.
const STEP: f64 = 100.0;
/// How far a wheel moves that turns whole pages.
const SCREENFUL: f64 = 800.0;
/// Two clicks within this and this near to each other make one that is counted twice.
const DOUBLE_MS: i64 = 500;
const DOUBLE_AWAY: f64 = 4.0;

pub(super) fn spot<Unit>(point: Point2D<f64, Unit>) -> Spot {
    Spot {
        x: point.x,
        y: point.y,
    }
}

pub(super) fn held(modifiers: Modifiers, buttons: MouseButtonSet) -> Held {
    Held::default()
        .and(Held::SHIFT, modifiers.shift())
        .and(Held::CONTROL, modifiers.ctrl())
        .and(Held::ALT, modifiers.alt())
        .and(Held::META, modifiers.meta())
        .and(Held::LEFT, buttons.contains(MouseButton::Primary))
        .and(Held::MIDDLE, buttons.contains(MouseButton::Auxiliary))
        .and(Held::RIGHT, buttons.contains(MouseButton::Secondary))
}

/// Pages know three buttons. The others go back and forward, and there is nowhere to go.
pub(super) const fn button(button: Option<MouseButton>) -> Option<Button> {
    match button {
        Some(MouseButton::Primary) => Some(Button::Left),
        Some(MouseButton::Auxiliary) => Some(Button::Middle),
        Some(MouseButton::Secondary) => Some(Button::Right),
        _ => None,
    }
}

/// How far the page goes right and down. The wheel tells the opposite.
pub(super) fn distance(delta: WheelDelta) -> Spot {
    let (x, y, unit) = match delta {
        WheelDelta::Pixels(by) => (by.x, by.y, 1.0),
        WheelDelta::Lines(by) => (by.x, by.y, STEP),
        WheelDelta::Pages(by) => (by.x, by.y, SCREENFUL),
    };
    Spot {
        x: -x * unit,
        y: -y * unit,
    }
}

/// A key that went down or up. `written` is what it writes, if the system said it.
pub(super) fn key(event: &KeyboardData, is_down: bool, written: Option<String>) -> Input {
    let key = event.key().to_string();
    let modifiers = event.modifiers();
    // With both the key right of the space bar is held, which writes other letters.
    let is_command = modifiers.ctrl() != modifiers.alt() || modifiers.meta();
    let text = written.or_else(|| match event.key() {
        Key::Character(text) => Some(text),
        Key::Named(_) => None,
    });
    Input::Key {
        code: event.code().to_string(),
        key,
        text: text.filter(|_| is_down && !is_command),
        is_down,
        is_repeat: event.is_auto_repeating(),
        held: held(modifiers, MouseButtonSet::empty()),
    }
}

/// How often a button was pressed in a row.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Clicks {
    last: Option<(Button, Spot, i64)>,
    count: u8,
}

impl Clicks {
    /// One more, and which of a row it is: the second selects a word, the third a line.
    pub(super) fn press(&mut self, button: Button, at: Spot, now_ms: i64) -> u8 {
        let is_next = self.last.is_some_and(|(last, there, then)| {
            last == button
                && now_ms - then < DOUBLE_MS
                && (there.x - at.x).abs() < DOUBLE_AWAY
                && (there.y - at.y).abs() < DOUBLE_AWAY
        });
        self.count = if is_next { self.count % 3 + 1 } else { 1 };
        self.last = Some((button, at, now_ms));
        self.count
    }

    /// The one that is let go.
    pub(super) const fn count(&self) -> u8 {
        if self.count == 0 { 1 } else { self.count }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::html::geometry::euclid::Vector3D;
    use rstest::rstest;

    use super::*;

    const HERE: Spot = Spot { x: 10.0, y: 10.0 };
    const THERE: Spot = Spot { x: 30.0, y: 10.0 };

    #[test]
    fn clicks_at_once_in_one_place_are_counted() {
        let mut clicks = Clicks::default();
        let counts = [0, 100, 200, 300].map(|now| clicks.press(Button::Left, HERE, now));

        assert_eq!(counts, [1, 2, 3, 1]);
    }

    #[rstest]
    #[case::late(Button::Left, HERE, DOUBLE_MS)]
    #[case::elsewhere(Button::Left, THERE, 100)]
    #[case::another_button(Button::Right, HERE, 100)]
    fn others_are_the_first_of_a_row(#[case] button: Button, #[case] at: Spot, #[case] now: i64) {
        let mut clicks = Clicks::default();
        clicks.press(Button::Left, HERE, 0);

        assert_eq!(clicks.press(button, at, now), 1);
    }

    #[test]
    fn a_wheel_that_is_turned_down_moves_the_page_down() {
        let step = distance(WheelDelta::Lines(Vector3D::new(0.0, -1.0, 0.0)));

        assert_eq!(step, Spot { x: 0.0, y: STEP });
    }

    #[test]
    fn everything_that_is_held_is_told() {
        let buttons = MouseButtonSet::only(MouseButton::Secondary);
        let held = held(Modifiers::SHIFT | Modifiers::ALT, buttons);

        assert!(held.has(Held::SHIFT) && held.has(Held::ALT) && held.has(Held::RIGHT));
        assert!(!held.has(Held::CONTROL) && !held.has(Held::LEFT));
    }
}
