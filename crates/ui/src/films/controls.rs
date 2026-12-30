//! The buttons of a film or a song, as browsers draw them.

use dioxus::prelude::*;

use super::{Film, timeline::Timeline};
use crate::{
    layers::{Align, At, Floating, Handle, Side},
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
const SPEED: &str = "M10 8v8l6-4-6-4zM6.3 5L5.7 4.2C7.2 3 9 2.2 11 2v1c-1.8.2-3.4.9-4.7 2zM5 6.3l-.8-.6C3 7.2 2.2 9 2 11h1c.2-1.8.9-3.4 2-4.7zm0 11.4c-1.1-1.3-1.8-2.9-2-4.7H2c.2 2 1 3.8 2.2 5.4l.8-.7zm6.1 3.3c-1.8-.2-3.4-.9-4.7-2l-.6.8C7.2 21 9 21.8 11 22v-1zM22 12c0-5.2-3.9-9.4-9-10v1c4.5.5 8 4.3 8 9s-3.5 8.5-8 9v1c5.1-.5 9-4.8 9-10z";
const BACK: &str = "M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z";
const CHOSEN: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

/// How fast a film can be played, in percent.
const SPEEDS: [u16; 8] = [25, 50, 75, 100, 125, 150, 175, 200];

/// A round button.
#[component]
pub(super) fn Knob(
    shape: &'static str,
    label: String,
    #[props(default)] onmounted: Callback<Handle>,
    onpress: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            title: "{label}",
            "aria-label": "{label}",
            class: "w-8 h-8 flex-shrink-0 rounded-full flex items-center justify-center film-button outline-none focus-visible:ring-2 focus-visible:ring-current",
            onmounted: move |event| onmounted.call(Handle(event.data())),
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

/// `1:05`, or `1:01:05`, as browsers write it.
fn written(ms: u64) -> String {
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
            class: "text-[14px] leading-none whitespace-nowrap select-none",
            style: "font-variant-numeric:tabular-nums",
            {time(showing.moment.at_ms, length)}
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "no film is that long")]
fn share(at_ms: u64, length_ms: u64) -> f64 {
    if length_ms == 0 {
        0.0
    } else {
        (at_ms as f64 / length_ms as f64).min(1.0)
    }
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
    rsx! {
        Timeline {
            name: texts.get("native:player.position"),
            text: time(moment.at_ms, length),
            part,
            loaded,
            onchange: move |part: f64| {
                let Some(length) = length else {
                    return;
                };
                #[expect(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "it is a part of what is no longer than a film"
                )]
                let place = (length as f64 * part) as u64;
                film.seek(place);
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
            class: "flex items-center rounded-full",
            class: if is_open() { "film-pressed" },
            onmouseenter: move |_| is_open.set(true),
            onmouseleave: move |_| is_open.set(false),
            if is_open() {
                div { class: "w-[52px] ml-4 mr-1",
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
            Knob {
                shape: if loudness == 0 { SILENT } else { LOUD },
                label: texts.get(if loudness == 0 { "native:player.unmute" } else { "native:player.mute" }),
                onpress: move |()| film.toggle_sound(),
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

/// What a page of the menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Choices,
    Speeds,
}

/// Everything else that can be done with it.
#[component]
pub(super) fn More(
    film: Film,
    /// The sound is switched here, where there is no room for a button.
    #[props(default)]
    has_sound: bool,
    onsave: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut anchor = use_signal(|| None::<Handle>);
    let mut page = use_signal(|| None::<Page>);
    let showing = film.now();
    let speed = showing.speed;
    let is_silent = showing.loudness() == 0;
    rsx! {
        Knob {
            shape: MORE,
            label: texts.get("native:player.more"),
            onmounted: move |handle| anchor.set(Some(handle)),
            onpress: move |()| {
                let next = page.peek().is_none().then_some(Page::Choices);
                page.set(next);
            },
        }
        if let (Some(shown), Some(anchor)) = (page(), anchor()) {
            Floating {
                at: At::Element(anchor),
                side: Side::Above,
                align: Align::End,
                gap: 0.0,
                ondismiss: move |()| page.set(None),
                div {
                    role: "menu",
                    class: "min-w-[200px] rounded-[2px] overflow-hidden film-menu text-[12px] shadow-lg",
                    match shown {
                        Page::Choices => rsx! {
                            if has_sound {
                                Line {
                                    shape: if is_silent { SILENT } else { LOUD },
                                    label: texts.get(if is_silent { "native:player.unmute" } else { "native:player.mute" }),
                                    onpress: move |()| {
                                        page.set(None);
                                        film.toggle_sound();
                                    },
                                }
                            }
                            Line {
                                shape: SAVE,
                                label: texts.get("native:player.download"),
                                onpress: move |()| {
                                    page.set(None);
                                    onsave.call(());
                                },
                            }
                            Line {
                                shape: SPEED,
                                label: texts.get("native:player.speed"),
                                onpress: move |()| page.set(Some(Page::Speeds)),
                            }
                        },
                        Page::Speeds => rsx! {
                            Line {
                                shape: BACK,
                                label: texts.get("native:player.speed"),
                                onpress: move |()| page.set(Some(Page::Choices)),
                            }
                            for percent in SPEEDS {
                                Line {
                                    key: "{percent}",
                                    shape: if percent == speed { CHOSEN } else { "" },
                                    label: if percent == 100 {
                                        texts.get("native:player.normal")
                                    } else {
                                        times(percent)
                                    },
                                    onpress: move |()| {
                                        page.set(None);
                                        film.set_speed(percent);
                                    },
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

/// `1.25` for 125 percent.
fn times(percent: u16) -> String {
    format!("{}", f64::from(percent) / 100.0)
}

#[component]
fn Line(shape: &'static str, label: String, onpress: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "menuitem",
            class: "w-full h-[46px] px-4 flex items-center gap-4 text-left film-button outline-none",
            onclick: move |event| {
                event.stop_propagation();
                onpress.call(());
            },
            Icon { shape, size: 24, class: "flex-shrink-0" }
            span { class: "whitespace-nowrap", {label} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_written_as_in_browsers() {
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
    fn speeds_are_written_without_needless_digits() {
        assert_eq!(SPEEDS.map(times)[..5], ["0.25", "0.5", "0.75", "1", "1.25"]);
    }
}
