//! The buttons of a film or a song.

use dioxus::prelude::*;
use veyvox_call::player::FilmState;

use super::{Film, timeline::Timeline};
use crate::{
    layers::{At, Handle, Item, Menu, action, use_layers},
    parts::Icon,
    texts::use_texts,
};

const PLAY: &str = "M8 5v14l11-7z";
const PAUSE: &str = "M6 19h4V5H6v14zm8-14v14h4V5h-4z";
const LOUD: &str = "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z";
const SILENT: &str = "M16.5 12c0-1.77-1.02-3.29-2.5-4.03v2.21l2.45 2.45c.03-.2.05-.41.05-.63zm2.5 0c0 .94-.2 1.82-.54 2.64l1.51 1.51C20.63 14.91 21 13.5 21 12c0-4.28-2.99-7.86-7-8.77v2.06c2.89.86 5 3.54 5 6.71zM4.27 3L3 4.27 7.73 9H3v6h4l5 5v-6.73l4.25 4.25c-.67.52-1.42.93-2.25 1.18v2.06c1.38-.31 2.63-.95 3.69-1.81L19.73 21 21 19.73l-9-9L4.27 3zM12 4L9.91 6.09 12 8.18V4z";
const FILL: &str = "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z";
const SHRINK: &str =
    "M5 16h3v3h2v-5H5v2zm3-8H5v2h5V5H8v3zm6 11h2v-3h3v-2h-5v5zm2-11V5h-2v5h5V8h-3z";
const MORE: &str = "M12 8c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm0 2c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0 6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z";
const SAVE: &str = "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z";
const SPEED: &str = "M20.38 8.57l-1.23 1.85a8 8 0 0 1-.22 7.58H5.07A8 8 0 0 1 15.58 6.85l1.85-1.23A10 10 0 0 0 3.35 19a2 2 0 0 0 1.72 1h13.85a2 2 0 0 0 1.74-1 10 10 0 0 0-.27-10.44zm-9.79 6.84a2 2 0 0 0 2.83 0l5.66-8.49-8.49 5.66a2 2 0 0 0 0 2.83z";
const AGAIN: &str = "M12 5V1L7 6l5 5V7c3.31 0 6 2.69 6 6s-2.69 6-6 6-6-2.69-6-6H4c0 4.42 3.58 8 8 8s8-3.58 8-8-3.58-8-8-8z";
const CHOSEN: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

const KNOB: &str = "w-8 h-8 flex-shrink-0 rounded-lg flex items-center justify-center outline-none transition-colors touch-hit text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover focus-visible:ring-2 focus-visible:ring-accent-primary";

/// How fast a film can be played, in percent.
const SPEEDS: [u16; 8] = [25, 50, 75, 100, 125, 150, 175, 200];

/// A small button.
#[component]
fn Knob(shape: &'static str, label: String, onpress: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            title: "{label}",
            "aria-label": "{label}",
            class: KNOB,
            onclick: move |event| {
                event.stop_propagation();
                onpress.call(());
            },
            ondoubleclick: move |event| event.stop_propagation(),
            Icon { shape, size: 20 }
        }
    }
}

/// Plays it, or stops it where it is.
#[component]
pub(super) fn PlayKnob(film: Film) -> Element {
    let texts = use_texts();
    let is_wanted = film.now().is_wanted();
    rsx! {
        Knob {
            shape: if is_wanted { PAUSE } else { PLAY },
            label: texts.get(if is_wanted { "native:player.pause" } else { "native:player.play" }),
            onpress: move |()| film.toggle(),
        }
    }
}

/// The same as a large button in the colour of Veyvox, `size` pixels wide.
#[component]
pub(super) fn MainKnob(film: Film, size: u32) -> Element {
    let texts = use_texts();
    let showing = film.now();
    let (shape, label) = match showing.moment.state {
        FilmState::Over => (AGAIN, "native:player.again"),
        _ if showing.is_wanted() => (PAUSE, "native:player.pause"),
        _ => (PLAY, "native:player.play"),
    };
    let label = texts.get(label);
    rsx! {
        button {
            r#type: "button",
            title: "{label}",
            "aria-label": "{label}",
            class: "flex-shrink-0 rounded-full flex items-center justify-center bg-accent-primary hover:bg-accent-primary-hover text-white shadow-lg outline-none transition-all hover:scale-105 active:scale-95 focus-visible:ring-2 focus-visible:ring-white/70",
            style: "width:{size}px;height:{size}px",
            onclick: move |event| {
                event.stop_propagation();
                film.toggle();
            },
            ondoubleclick: move |event| event.stop_propagation(),
            Icon { shape, size: size / 2 }
        }
    }
}

/// `1:05`, or `1:01:05` if there are hours.
pub(super) fn written(ms: u64) -> String {
    let seconds = ms / 1_000;
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// How far it is, and how long.
fn time(at_ms: u64, length_ms: Option<u64>) -> String {
    match length_ms {
        Some(length) => format!("{} / {}", written(at_ms), written(length)),
        None => written(at_ms),
    }
}

/// The time as a text. `length_ms` is what is known before it is open.
#[component]
pub(super) fn Time(
    film: Film,
    #[props(!optional)] length_ms: Option<u64>,
    /// Without its length, where there is no room for it.
    #[props(default)]
    is_short: bool,
) -> Element {
    let showing = film.now();
    let length = showing.facts.length_ms.or(length_ms).filter(|_| !is_short);
    rsx! {
        span {
            class: "text-xs font-medium leading-none whitespace-nowrap select-none text-txt-secondary",
            style: "font-variant-numeric:tabular-nums",
            {time(showing.moment.at_ms, length)}
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "no film is that long")]
pub(super) fn share(at_ms: u64, length_ms: u64) -> f64 {
    if length_ms == 0 {
        0.0
    } else {
        (at_ms as f64 / length_ms as f64).min(1.0)
    }
}

/// The moment after this part of a film.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is a part of what is no longer than a film"
)]
fn place(part: f64, length_ms: u64) -> u64 {
    (length_ms as f64 * part) as u64
}

/// Where it is. Another place can be chosen.
#[component]
pub(super) fn Position(film: Film) -> Element {
    let texts = use_texts();
    let showing = film.now();
    let length = showing.facts.length_ms;
    let moment = showing.moment;
    let part = length.map_or(0.0, |length| share(moment.at_ms, length));
    let loaded = length.map_or(0.0, |length| share(moment.loaded_ms, length));
    let hint = use_callback(move |part: f64| {
        let length = film.peek().facts.length_ms.unwrap_or_default();
        written(place(part, length))
    });
    rsx! {
        Timeline {
            name: texts.get("native:player.position"),
            text: time(moment.at_ms, length),
            part,
            loaded,
            hint: length.map(|_| hint),
            onchange: move |part: f64| {
                if let Some(length) = length {
                    film.seek(place(part, length));
                }
            },
        }
    }
}

/// How loud it is. The line for that comes with the mouse.
#[component]
pub(super) fn Volume(film: Film) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    let loudness = film.now().loudness();
    rsx! {
        div {
            class: "flex items-center",
            onmouseenter: move |_| is_open.set(true),
            onmouseleave: move |_| is_open.set(false),
            Knob {
                shape: if loudness == 0 { SILENT } else { LOUD },
                label: texts.get(if loudness == 0 { "native:player.unmute" } else { "native:player.mute" }),
                onpress: move |()| film.toggle_sound(),
            }
            if is_open() {
                div { class: "w-14 ml-1 mr-2",
                    Timeline {
                        name: texts.get("native:player.volume"),
                        text: "{loudness}%",
                        part: f64::from(loudness) / 100.0,
                        loaded: 0.0,
                        onchange: move |part: f64| {
                            #[expect(
                                clippy::cast_possible_truncation,
                                clippy::cast_sign_loss,
                                reason = "it is a percentage"
                            )]
                            let percent = (part * 100.0).round() as u16;
                            film.set_volume(percent);
                        },
                    }
                }
            }
        }
    }
}

/// Shows it on the whole screen, or ends that.
#[component]
pub(super) fn Fill(is_full: bool, onpress: Callback<()>) -> Element {
    let texts = use_texts();
    rsx! {
        Knob {
            shape: if is_full { SHRINK } else { FILL },
            label: texts.get(if is_full { "voice:controls.exitFullscreen" } else { "voice:controls.fullscreen" }),
            onpress,
        }
    }
}

/// Everything else that can be done with it.
#[component]
pub(super) fn More(
    film: Film,
    menu: Menu,
    /// The sound is switched here, where there is no room for a button.
    #[props(default)]
    has_sound: bool,
    onsave: Callback<()>,
) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let is_open = menu.is_open();
    let label = texts.get("native:player.more");
    let items = move || {
        let showing = film.peek();
        let is_silent = showing.loudness() == 0;
        let speeds = SPEEDS.map(|percent| {
            let shape = if percent == showing.speed { CHOSEN } else { "" };
            action(times(percent), shape, move || film.set_speed(percent))
        });
        let mut items = vec![
            action(texts.get("native:player.download"), SAVE, move || {
                onsave.call(());
            }),
            Item::More {
                label: texts.get("native:player.speed"),
                icon: Some(SPEED),
                items: speeds.to_vec(),
            },
        ];
        if has_sound {
            let (label, shape) = if is_silent {
                ("native:player.unmute", LOUD)
            } else {
                ("native:player.mute", SILENT)
            };
            let switch = action(texts.get(label), shape, move || film.toggle_sound());
            items.insert(0, switch);
        }
        items
    };
    rsx! {
        button {
            r#type: "button",
            title: "{label}",
            "aria-label": "{label}",
            "aria-haspopup": "menu",
            "aria-expanded": "{is_open}",
            class: "{KNOB}",
            class: if is_open { "bg-interactive-hover" },
            onmounted: move |event| button.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                event.stop_propagation();
                // Another press closes the menu, and does not open it once more.
                layers.press_opener(button.peek().as_ref());
            },
            onclick: move |event| {
                event.stop_propagation();
                if menu.is_open() {
                    menu.close();
                } else if let Some(button) = button.peek().clone() {
                    menu.show(At::Element(button), items());
                }
            },
            ondoubleclick: move |event| event.stop_propagation(),
            Icon { shape: MORE, size: 20 }
        }
    }
}

/// How fast it plays, if that is not as usual. A press makes it so.
#[component]
pub(super) fn Speed(film: Film) -> Element {
    let texts = use_texts();
    let speed = film.now().speed;
    if speed == 100 {
        return rsx! {};
    }
    rsx! {
        button {
            r#type: "button",
            title: texts.get("native:player.speed"),
            class: "h-6 px-2 flex-shrink-0 rounded-full text-xs font-semibold text-accent-primary bg-accent-primary/15 hover:bg-accent-primary/25 outline-none transition-colors touch-hit",
            onclick: move |event| {
                event.stop_propagation();
                film.set_speed(100);
            },
            ondoubleclick: move |event| event.stop_propagation(),
            {times(speed)}
        }
    }
}

/// `1.25×` for 125 percent.
fn times(percent: u16) -> String {
    format!("{}×", f64::from(percent) / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_written_if_there_are_some() {
        assert_eq!(time(0, Some(2_000)), "0:00 / 0:02");
        assert_eq!(time(61_500, Some(3_661_000)), "1:01 / 1:01:01");
        assert_eq!(time(5_000, None), "0:05");
    }

    #[test]
    fn a_film_of_no_length_is_at_its_beginning() {
        assert!(share(5, 0).abs() < f64::EPSILON);
        assert!((share(30, 20) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_part_of_a_film_is_a_moment_of_it() {
        assert_eq!(
            [0.0, 0.5, 1.0].map(|part| place(part, 90_000)),
            [0, 45_000, 90_000]
        );
    }

    #[test]
    fn speeds_are_written_without_needless_digits() {
        assert_eq!(
            SPEEDS.map(times)[..5],
            ["0.25×", "0.5×", "0.75×", "1×", "1.25×"]
        );
    }
}
