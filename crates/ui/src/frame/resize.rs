//! The right border of the left column, which can be dragged.

use dioxus::{html::input_data::MouseButton, prelude::*};

use crate::{
    host::{now_ms, use_host},
    layers::{Corner, Dragging},
    measure,
    settings::use_settings,
};

const WIDTH: u16 = 312;
const NARROWEST: u16 = 252;
const WIDEST: u16 = 492;
/// How far an arrow key moves the border, and how much further with Shift.
const STEP: f64 = 16.0;
const LARGE_STEPS: f64 = 4.0;
/// Two presses within this time are a double click.
const DOUBLE_MS: i64 = 500;

/// How wide the column is.
pub(super) fn use_width() -> Memo<u16> {
    let settings = use_settings();
    use_memo(move || {
        let width = settings.read().left_width.unwrap_or(WIDTH);
        width.clamp(NARROWEST, WIDEST)
    })
}

/// A width that can be, near to what is wanted.
fn allowed(wanted: f64) -> u16 {
    let wanted = wanted.clamp(NARROWEST.into(), WIDEST.into()).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is a whole number between two that fit"
    )]
    let width = wanted as u16;
    width
}

/// A press on the border: where the mouse was, and how wide the column.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grip {
    x: f64,
    width: u16,
}

#[component]
pub(super) fn ResizeHandle(label: String) -> Element {
    let mut settings = use_settings();
    let host = use_host();
    let width = use_width();
    let mut grip = use_signal(|| None::<Grip>);
    let mut pressed_at = use_signal(|| 0_i64);
    let show = move |wanted: f64| {
        let wanted = Some(allowed(wanted));
        if settings.peek().left_width != wanted {
            settings.write().left_width = wanted;
        }
    };
    let keep = use_callback(move |()| settings.peek().save(&*host));
    let color = if grip().is_some() {
        "bg-accent-primary/70"
    } else {
        "hover:bg-accent-primary/40 focus-visible:bg-accent-primary/40"
    };
    rsx! {
        div {
            role: "separator",
            "aria-orientation": "vertical",
            "aria-label": label.clone(),
            "aria-valuemin": NARROWEST,
            "aria-valuemax": WIDEST,
            "aria-valuenow": width(),
            tabindex: 0,
            title: label,
            "data-drag": "",
            class: "absolute inset-y-0 right-0 z-20 w-1 cursor-col-resize outline-none {color}",
            onmousedown: {
                let mut show = show;
                move |event: MouseEvent| {
                    if event.trigger_button() != Some(MouseButton::Primary) {
                        return;
                    }
                    let now = now_ms();
                    if now - pressed_at.replace(now) < DOUBLE_MS {
                        show(WIDTH.into());
                        keep.call(());
                        return;
                    }
                    let x = measure::point(&event).x;
                    grip.set(Some(Grip { x, width: *width.peek() }));
                }
            },
            onkeydown: {
                let mut show = show;
                move |event: KeyboardEvent| {
                    let direction = match event.key() {
                        Key::Named(NamedKey::ArrowRight) => 1.0,
                        Key::Named(NamedKey::ArrowLeft) => -1.0,
                        _ => return,
                    };
                    event.prevent_default();
                    let steps = if event.modifiers().shift() { LARGE_STEPS } else { 1.0 };
                    show(f64::from(*width.peek()) + direction * steps * STEP);
                    keep.call(());
                }
            },
        }
        if let Some(from) = grip() {
            Dragging {
                cursor: "cursor-col-resize",
                onmove: {
                    let mut show = show;
                    move |at: Corner| show(f64::from(from.width) + at.x - from.x)
                },
                onend: move |()| {
                    grip.set(None);
                    keep.call(());
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::between(300.4, 300)]
    #[case::too_narrow(-5.0, NARROWEST)]
    #[case::too_wide(9000.0, WIDEST)]
    fn the_column_stays_as_wide_as_is_allowed(#[case] wanted: f64, #[case] width: u16) {
        assert_eq!(allowed(wanted), width);
    }
}
