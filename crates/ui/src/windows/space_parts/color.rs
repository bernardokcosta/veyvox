//! A colour of any kind, for a role or the owner.

use std::rc::Rc;

use dioxus::prelude::*;

use super::Field;
use crate::{
    layers::{Align, At, Corner, Dragging, Floating, Handle, Side},
    measure,
    parts::Slider,
    texts::use_texts,
};

const PRESETS: [&str; 10] = [
    "#b9bbbe", "#a5f3c4", "#ffc9a9", "#c4b5fd", "#93c5fd", "#fbbf24", "#fda4af", "#f87171",
    "#60a5fa", "#34d399",
];
/// `#rrggbb`.
const HEX_LENGTH: usize = 7;

/// How large the square is in which a shade is chosen.
const WIDTH: f64 = 200.0;
const HEIGHT: f64 = 130.0;

/// Whether this is a whole colour.
pub(crate) fn is_color(text: &str) -> bool {
    text.len() == HEX_LENGTH && is_beginning(text)
}

/// Whether it can become one.
fn is_beginning(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|digits| {
        digits.len() < HEX_LENGTH && digits.chars().all(|digit| digit.is_ascii_hexdigit())
    })
}

/// A colour as somebody chooses it: which, how strong, and how bright.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shade {
    /// From 0 to 360.
    hue: f64,
    /// From 0 to 1, as the next.
    strength: f64,
    brightness: f64,
}

impl Shade {
    fn of(color: &str) -> Self {
        let part = |from: usize| {
            let digits = color.get(from..from + 2);
            let value = digits.and_then(|digits| u8::from_str_radix(digits, 16).ok());
            f64::from(value.unwrap_or_default()) / 255.0
        };
        let (red, green, blue) = (part(1), part(3), part(5));
        let most = red.max(green).max(blue);
        let range = most - red.min(green).min(blue);
        let sixth = if range == 0.0 {
            0.0
        } else if red >= most {
            ((green - blue) / range).rem_euclid(6.0)
        } else if green >= most {
            (blue - red) / range + 2.0
        } else {
            (red - green) / range + 4.0
        };
        Self {
            hue: sixth * 60.0,
            strength: if most == 0.0 { 0.0 } else { range / most },
            brightness: most,
        }
    }

    fn hex(self) -> String {
        let part = |shift: f64| {
            let sixth = (shift + self.hue / 60.0).rem_euclid(6.0);
            let away = sixth.min(4.0 - sixth).clamp(0.0, 1.0);
            let value = self.brightness * (1.0 - self.strength * away);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "it is from 0 to 255"
            )]
            let whole = (value * 255.0).round() as u8;
            whole
        };
        format!("#{:02x}{:02x}{:02x}", part(5.0), part(3.0), part(1.0))
    }
}

/// Lets somebody choose one of a few colours, or any other.
#[component]
pub(crate) fn ColorField(
    label: String,
    /// `None`: the default. Can be the beginning of one, while it is written.
    #[props(!optional)]
    value: Option<String>,
    fallback: &'static str,
    #[props(default)] is_off: bool,
    onchange: Callback<String>,
    /// Goes back to the default, where there is one.
    #[props(default)]
    onreset: Option<Callback<()>>,
) -> Element {
    let texts = use_texts();
    let mut anchor = use_signal(|| None::<Handle>);
    let mut is_open = use_signal(|| false);
    let shown = value.clone().filter(|color| is_color(color));
    let shown = shown.unwrap_or_else(|| fallback.to_owned());
    let shades = label.clone();
    let default = texts.get("spaces:roles.owner.colorDefault");
    rsx! {
        div {
            div { class: "block text-xs text-txt-secondary mb-1.5", {label.clone()} }
            div { class: "flex items-center gap-2 flex-wrap",
                if let Some(onreset) = onreset {
                    button {
                        r#type: "button",
                        "aria-pressed": "{value.is_none()}",
                        class: "h-7 px-2.5 rounded-full text-xs border-2 transition-all touch:h-10",
                        class: if value.is_none() { "border-white text-txt-primary" } else { "border-transparent text-txt-secondary hover:text-txt-primary bg-tint/[0.04]" },
                        disabled: is_off,
                        onclick: move |_| onreset.call(()),
                        {default.clone()}
                    }
                }
                for color in PRESETS {
                    button {
                        key: "{color}",
                        r#type: "button",
                        "aria-label": color,
                        "aria-pressed": "{value.as_deref() == Some(color)}",
                        class: "w-7 h-7 rounded-full border-2 transition-all touch:h-9 touch:w-9",
                        class: if value.as_deref() == Some(color) { "border-white scale-110" } else { "border-transparent hover:scale-105" },
                        style: "background-color:{color}",
                        disabled: is_off,
                        onclick: move |_| onchange.call(color.to_owned()),
                    }
                }
                button {
                    r#type: "button",
                    "aria-label": label,
                    "aria-expanded": "{is_open}",
                    class: "w-7 h-7 rounded-full border-2 border-border-soft hover:border-accent-primary transition-colors cursor-pointer",
                    style: "background:linear-gradient(135deg,#f87171,#4ade80,#60a5fa)",
                    disabled: is_off,
                    onmounted: move |event| anchor.set(Some(Handle(event.data()))),
                    onmousedown: move |event| {
                        if is_open() {
                            event.stop_propagation();
                        }
                    },
                    onclick: move |_| is_open.toggle(),
                }
                Field {
                    text: value.clone().unwrap_or_default(),
                    name: label.clone(),
                    placeholder: if value.is_none() { default } else { String::new() },
                    most: HEX_LENGTH,
                    class: "input-standard w-24 px-2 py-1 text-xs font-mono",
                    is_off,
                    onchange: move |text: String| {
                        if is_beginning(&text) {
                            onchange.call(text);
                        }
                    },
                }
            }
        }
        if let (true, Some(anchor)) = (is_open(), anchor()) {
            Floating {
                at: At::Element(anchor),
                side: Side::Below,
                align: Align::Center,
                ondismiss: move |()| is_open.set(false),
                Shades { color: shown, name: shades, onchange }
            }
        }
    }
}

/// A square of all shades of a colour, and a line of all colours.
#[component]
fn Shades(color: String, name: String, onchange: Callback<String>) -> Element {
    let mut shade = use_signal(|| Shade::of(&color));
    let mut square = use_signal(|| None::<Rc<MountedData>>);
    let mut held = use_signal(|| None::<Corner>);
    let mut choose = move |next: Shade| {
        shade.set(next);
        onchange.call(next.hex());
    };
    let mut go = move |x: f64, y: f64, from: Corner| {
        choose(Shade {
            strength: ((x - from.x) / WIDTH).clamp(0.0, 1.0),
            brightness: 1.0 - ((y - from.y) / HEIGHT).clamp(0.0, 1.0),
            ..shade()
        });
    };
    let Shade {
        hue,
        strength,
        brightness,
    } = shade();
    let pure = Shade {
        hue,
        strength: 1.0,
        brightness: 1.0,
    };
    rsx! {
        div { class: "glass rounded-lg p-3 space-y-3",
            div {
                "data-drag": "",
                class: "relative rounded cursor-pointer overflow-hidden",
                style: "width:{WIDTH}px;height:{HEIGHT}px;background:linear-gradient(to top,#000,transparent),linear-gradient(to right,#fff,{pure.hex()})",
                onmounted: move |event| square.set(Some(event.data())),
                onmousedown: move |event| {
                    let at = measure::point(&event);
                    let square = square.peek().clone();
                    async move {
                        if let Some(square) = square
                            && let Ok(around) = measure::around(&square).await
                        {
                            let from = Corner::new(around.min_x(), around.min_y());
                            held.set(Some(from));
                            go(at.x, at.y, from);
                        }
                    }
                },
                div {
                    class: "absolute w-3 h-3 rounded-full border-2 border-white pointer-events-none",
                    style: "left:{strength * WIDTH - 6.0}px;top:{(1.0 - brightness) * HEIGHT - 6.0}px;background-color:{shade().hex()};box-shadow:0 0 0 1px rgb(0 0 0 / 0.4)",
                }
            }
            div {
                div {
                    class: "h-2 rounded-full mb-1",
                    style: "background:linear-gradient(to right,#f00,#ff0,#0f0,#0ff,#00f,#f0f,#f00)",
                }
                Slider {
                    value: hue,
                    max: 359.0,
                    name,
                    onchange: move |hue| choose(Shade { hue, ..shade() }),
                }
            }
        }
        if let Some(from) = held() {
            Dragging {
                cursor: "cursor-pointer",
                onmove: move |at: Corner| go(at.x, at.y, from),
                onend: move |()| held.set(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("#ff0000")]
    #[case("#00ff00")]
    #[case("#0000ff")]
    #[case("#a5f3c4")]
    #[case("#fda4af")]
    #[case("#c4b5fd")]
    #[case("#000000")]
    #[case("#ffffff")]
    #[case("#b9bbbe")]
    fn a_color_stays_the_same_when_the_square_opens(#[case] color: &str) {
        assert_eq!(Shade::of(color).hex(), color);
    }

    #[rstest]
    #[case("#", true, false)]
    #[case("#12", true, false)]
    #[case("#12aBcD", true, true)]
    #[case("#12aBcDe", false, false)]
    #[case("12abcd", false, false)]
    #[case("#12x", false, false)]
    fn only_colors_are_written(#[case] text: &str, #[case] is_begun: bool, #[case] is_whole: bool) {
        assert_eq!(is_beginning(text), is_begun);
        assert_eq!(is_color(text), is_whole);
    }
}
