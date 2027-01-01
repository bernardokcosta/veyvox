//! A film with everything around it, and a song.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_call::player::FilmState;
use veyvox_client::time::sleep;

use super::{
    Film, Phase,
    controls::{Fill, MainKnob, More, PlayKnob, Position, Speed, Time, Volume, share, written},
    screen::Screen,
};
use crate::{
    calls::use_look,
    host::use_host,
    layers::{Above, Kind, focus, use_menu},
    layout::use_layout,
    parts::Spinner,
};

/// How long the mouse rests before the buttons go, while it plays.
const REST: Duration = Duration::from_millis(2500);
/// Below this width not every button has room.
const NARROW: f64 = 280.0;
/// How far the keys go.
const JUMP_MS: u64 = 5_000;
const VOLUME_STEP: u16 = 10;

/// Whether the buttons over a film can be seen. They stay while it does not play.
#[derive(Clone, Copy, PartialEq)]
struct Cover {
    is_near: Signal<bool>,
    /// Goes up whenever the mouse moves.
    moves: Signal<u32>,
}

fn use_cover() -> Cover {
    let is_near = use_signal(|| false);
    let moves = use_signal(|| 0);
    Cover { is_near, moves }
}

impl Cover {
    fn show(mut self) {
        let turn = self.moves.peek().wrapping_add(1);
        self.moves.set(turn);
        if !*self.is_near.peek() {
            self.is_near.set(true);
        }
        spawn(async move {
            sleep(REST).await;
            if *self.moves.peek() == turn {
                self.is_near.set(false);
            }
        });
    }

    fn hide(mut self) {
        self.is_near.set(false);
    }
}

/// Does what a key means for a film. Whether it means something.
fn press(film: Film, key: &Key) -> bool {
    let showing = film.peek();
    let at_ms = showing.moment.at_ms;
    match key {
        Key::Character(text) if text == " " => film.toggle(),
        Key::Named(NamedKey::ArrowLeft) => film.seek(at_ms.saturating_sub(JUMP_MS)),
        Key::Named(NamedKey::ArrowRight) => film.seek(at_ms + JUMP_MS),
        Key::Named(NamedKey::ArrowUp) => {
            film.set_volume((showing.loudness() + VOLUME_STEP).min(100));
        }
        Key::Named(NamedKey::ArrowDown) => {
            film.set_volume(showing.loudness().saturating_sub(VOLUME_STEP));
        }
        Key::Character(text) if text.eq_ignore_ascii_case("m") => film.toggle_sound(),
        _ => return false,
    }
    true
}

/// A film with its buttons. It is as large as what it is in.
#[component]
pub(crate) fn Player(
    film: Film,
    /// The address of a picture that is there before it plays.
    #[props(!optional)]
    still: Option<String>,
    /// How long it is, if that is known before it is open.
    #[props(!optional)]
    length_ms: Option<u64>,
    /// Somebody wants to keep the file.
    onsave: Callback<()>,
) -> Element {
    let host = use_host();
    let look = use_look();
    let mut is_full = use_signal(|| false);
    let fill = use_callback(move |next: bool| {
        if *is_full.peek() != next {
            is_full.set(next);
            // A call may have had the whole screen before.
            host.set_full_screen(next || *look.is_full.peek());
        }
    });
    use_drop(move || fill.call(false));
    rsx! {
        if is_full() {
            div { class: "w-full h-full bg-black" }
            Above { kind: Kind::Dialog, ondismiss: move |()| fill.call(false),
                div { class: "fixed inset-0 z-[200] bg-black",
                    Shown {
                        film,
                        still,
                        length_ms,
                        is_full: true,
                        onfill: move |()| fill.call(false),
                        onsave,
                    }
                }
            }
        } else {
            Shown {
                film,
                still,
                length_ms,
                is_full: false,
                onfill: move |()| fill.call(true),
                onsave,
            }
        }
    }
}

#[component]
fn Shown(
    film: Film,
    #[props(!optional)] still: Option<String>,
    #[props(!optional)] length_ms: Option<u64>,
    is_full: bool,
    onfill: Callback<()>,
    onsave: Callback<()>,
) -> Element {
    let cover = use_cover();
    let menu = use_menu();
    let is_pocket = use_layout().is_pocket();
    let mut is_narrow = use_signal(|| false);
    let showing = film.now();
    let is_covered =
        showing.moment.state != FilmState::Playing || (cover.is_near)() || menu.is_open();
    // Before the first picture there is the one that was made of it, and nothing else.
    let has_begun =
        showing.is_seen && (showing.moment.at_ms > 0 || showing.is_wanted() || still.is_none());
    let has_sound = showing.facts.has_sound || showing.phase != Phase::Open;
    let is_loading = showing.is_wanted()
        && (showing.phase == Phase::Opening || showing.moment.state == FilmState::Waiting);
    let is_bare = still.is_none() && !has_begun;
    let is_over = showing.moment.state == FilmState::Over;
    // Nobody played it yet, so there is nothing to change about it either.
    let is_fresh = !is_over && !showing.is_wanted() && showing.moment.at_ms == 0;
    let length = showing.facts.length_ms.or(length_ms);
    let part = length.map_or(0.0, |length| share(showing.moment.at_ms, length));
    rsx! {
        div {
            tabindex: "0",
            class: "relative w-full h-full overflow-hidden outline-none",
            class: if is_bare { "bg-surface-input" },
            class: if !is_covered { "cursor-none" },
            onmounted: move |event| async move {
                if is_full {
                    // The keys are for it now, and the mouse says nothing before it moves.
                    cover.show();
                    focus(&event).await;
                }
            },
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    let next = size.width < NARROW;
                    if *is_narrow.peek() != next {
                        is_narrow.set(next);
                    }
                }
            },
            onmousemove: move |_| {
                // A finger has no way to come near before it presses.
                if !is_pocket {
                    cover.show();
                }
            },
            onmouseleave: move |_| cover.hide(),
            onclick: move |_| {
                if is_pocket && !is_covered {
                    cover.show();
                } else {
                    film.toggle();
                }
            },
            ondoubleclick: move |_| onfill.call(()),
            onkeydown: move |event| {
                let is_fill = matches!(event.key(), Key::Character(text) if text.eq_ignore_ascii_case("f"));
                if is_fill {
                    onfill.call(());
                }
                if is_fill || press(film, &event.key()) {
                    event.prevent_default();
                    event.stop_propagation();
                    cover.show();
                }
            },
            div { class: "absolute inset-0", Screen { film } }
            if let Some(still) = still.filter(|_| !has_begun) {
                img { src: "{still}", alt: "", class: "absolute inset-0 w-full h-full object-contain" }
            }
            if is_loading {
                div { class: "absolute inset-0 flex items-center justify-center pointer-events-none text-white drop-shadow-lg",
                    Spinner { size: if is_full { 56 } else { 40 } }
                }
            }
            if is_fresh || is_over {
                div { class: "absolute inset-0 flex items-center justify-center pointer-events-none",
                    div { class: "pointer-events-auto",
                        MainKnob { film, size: if is_full { 72 } else { 52 } }
                    }
                }
            }
            if is_fresh {
                if let Some(length) = length {
                    div {
                        class: "absolute left-2 bottom-2 px-2 py-1 rounded-lg glass-bubble text-[11px] font-medium leading-none text-txt-primary pointer-events-none",
                        style: "font-variant-numeric:tabular-nums",
                        {written(length)}
                    }
                }
                div { class: "absolute right-2 bottom-2 rounded-lg glass-bubble flex",
                    Fill { is_full, onpress: onfill }
                    More { film, menu, onsave }
                }
            } else {
                // How far it is stays to be seen.
                div {
                    class: "absolute left-0 bottom-0 h-0.5 bg-accent-primary pointer-events-none transition-opacity duration-200",
                    class: if is_covered { "opacity-0" } else { "opacity-100" },
                    style: "width:{part * 100.0}%",
                }
                div {
                    class: "absolute flex justify-center transition-all duration-200",
                    class: if is_full { "inset-x-6 bottom-6" } else { "inset-x-2 bottom-2" },
                    class: if is_covered { "opacity-100" } else { "opacity-0 translate-y-1 pointer-events-none" },
                    div {
                        class: "w-full max-w-4xl rounded-xl glass-bubble px-1.5 pt-1.5 pb-1 cursor-default",
                        onclick: move |event| event.stop_propagation(),
                        ondoubleclick: move |event| event.stop_propagation(),
                        div { class: "px-1.5", Position { film } }
                        div { class: "flex items-center gap-0.5",
                            PlayKnob { film }
                            if has_sound && !is_narrow() {
                                Volume { film }
                            }
                            div { class: "ml-1.5 flex-1 min-w-0", Time { film, length_ms, is_short: is_narrow() } }
                            Speed { film }
                            More { film, menu, has_sound: has_sound && is_narrow(), onsave }
                            Fill { is_full, onpress: onfill }
                        }
                    }
                }
            }
        }
    }
}

/// A song in one line.
#[component]
pub(crate) fn Song(
    film: Film,
    #[props(!optional)] length_ms: Option<u64>,
    onsave: Callback<()>,
) -> Element {
    let menu = use_menu();
    rsx! {
        div {
            tabindex: "0",
            class: "w-full flex items-center gap-1 outline-none",
            onkeydown: move |event| {
                if press(film, &event.key()) {
                    event.prevent_default();
                    event.stop_propagation();
                }
            },
            MainKnob { film, size: 36 }
            div { class: "flex-1 min-w-0 ml-2 mr-1",
                Position { film }
                Time { film, length_ms }
            }
            Speed { film }
            Volume { film }
            More { film, menu, onsave }
        }
    }
}
