//! Opens the sounds of the call's space, in a small panel above the button.

use dioxus::prelude::*;
use veyvox_protocol::soundboard::Sound;

use super::{
    board::{Hall, use_board},
    marks::{EXPAND, PlayingBars, Volume},
};
use crate::{
    calls::use_call,
    layers::{Align, At, Floating, Handle, Sheet, Side, use_layers},
    layout::use_layout,
    parts::{Icon, shapes},
    texts::use_texts,
    windows::{Window, use_windows},
};

/// So few sounds are seen at once, and need no field to search them.
const SEARCH_FROM: usize = 11;

/// Nothing outside of a voice channel.
#[component]
pub(crate) fn SoundboardButton(
    class: String,
    /// For a bar that hides itself.
    #[props(default)]
    onopen: Option<Callback<bool>>,
) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let windows = use_windows();
    let board = use_board();
    let hall = use_hall();
    let is_connected =
        use_call(|session| session.connection() == veyvox_call::session::Connection::Connected);
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let mut show = move |next: Option<Handle>| {
        if let Some(onopen) = onopen {
            onopen.call(next.is_some());
        }
        board.set_open(next.is_some());
        open.set(next);
    };
    use_drop(move || {
        if open.peek().is_some() {
            board.set_open(false);
        }
    });
    // Whoever leaves the call does not find it open in the next one.
    use_effect(use_reactive!(|(hall, is_connected)| {
        let _ = (hall, is_connected);
        if open.peek().is_some() {
            show(None);
        }
    }));
    let is_full_open = use_memo(move || windows.is_open(&Window::Soundboard))();
    let Some(hall) = hall else {
        return rsx! {};
    };
    rsx! {
        button {
            r#type: "button",
            disabled: !is_connected,
            class: "{class} disabled:opacity-40",
            title: texts.get("voice:soundboard.title"),
            "aria-haspopup": "dialog",
            "aria-expanded": "{open.read().is_some() || is_full_open}",
            onmounted: move |event| button.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(button.peek().as_ref());
            },
            onclick: move |_| {
                let next = button().filter(|_| open.peek().is_none());
                show(next);
            },
            Icon { shape: shapes::SOUNDBOARD, size: 20 }
        }
        if let Some(at) = open() {
            QuickPanel { at: At::Element(at), hall, onclose: move |()| show(None) }
        }
    }
}

/// The voice channel of the call and its space, whether or not anything is heard yet.
pub(super) fn use_hall() -> Option<Hall> {
    let channel = use_call(|session| session.room().filter(|room| !room.is_direct));
    let channel = use_memo(use_reactive!(|channel| channel));
    crate::account::use_view(move |world| {
        let channel = channel()?.id;
        let (space, _) = world.channel(channel)?;
        Some(Hall {
            space: space.space.id,
            channel,
        })
    })
    .flatten()
}

/// The sounds, a search and how loud they are. What is changed of them is in the window.
#[component]
fn QuickPanel(at: At, hall: Hall, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let layout = use_layout();
    let content = rsx! {
        div { class: "flex items-center justify-between gap-2",
            h2 { class: "min-w-0 truncate text-sm font-semibold text-txt-primary",
                {texts.get("voice:soundboard.title")}
            }
            button {
                r#type: "button",
                title: texts.get("voice:soundboard.openFull"),
                "aria-label": texts.get("voice:soundboard.openFull"),
                class: "w-8 h-8 -my-1 shrink-0 flex items-center justify-center rounded-lg text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors touch:w-10 touch:h-10",
                onclick: move |_| {
                    windows.open(Window::Soundboard);
                    onclose.call(());
                },
                Icon { shape: EXPAND, size: 18 }
            }
        }
        Sounds { hall }
        div { class: "border-t border-tint/[0.06] pt-2", Volume {} }
    };
    if layout.is_pocket() {
        return rsx! {
            Sheet { name: texts.get("voice:soundboard.title"), class: "glass-modal", onclose,
                div { class: "px-4 pt-2 pb-4 flex flex-col gap-3", {content} }
            }
        };
    }
    rsx! {
        Floating { at, side: Side::Above, align: Align::Center, gap: 12.0, ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": texts.get("voice:soundboard.title"),
                class: "w-[348px] glass rounded-xl p-3 flex flex-col gap-3",
                {content}
            }
        }
    }
}

#[component]
fn Sounds(hall: Hall) -> Element {
    let texts = use_texts();
    let board = use_board();
    let layout = use_layout();
    let mut query = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    use_hook(|| board.load(hall.space));
    let entry = board.entry(hall.space);
    let can_play = use_memo(move || board.plays_in().is_some())();
    let refused = use_callback(move |why| problem.set(Some(why)));
    let play = use_callback(move |sound: Sound| {
        problem.set(None);
        board.play(hall, &sound, refused);
    });
    let Some(known) = entry.board else {
        return rsx! {
            Missing { hall, problem: entry.problem }
        };
    };
    let settings = known.settings;
    let is_empty = known.sounds.is_empty();
    let can_search = known.sounds.len() >= SEARCH_FROM;
    let found: Vec<Sound> = {
        let term = query.read().trim().to_lowercase();
        let has_term = |sound: &Sound| !can_search || sound.name.to_lowercase().contains(&term);
        known.sounds.into_iter().filter(has_term).collect()
    };
    let is_none = found.is_empty();
    let (starred, others): (Vec<Sound>, Vec<Sound>) = {
        let kept = board.kept();
        let kept = kept.read();
        found
            .into_iter()
            .partition(|sound| kept.is_favorite(hall.space, sound.id))
    };
    let has_both = !starred.is_empty() && !others.is_empty();
    let groups = [
        (starred, "voice:soundboard.favorites", true),
        (others, "voice:soundboard.allSounds", has_both),
    ];
    let height = if can_search {
        "h-[45vh] max-h-80"
    } else {
        "max-h-80"
    };
    rsx! {
        if can_search {
            input {
                r#type: "search",
                class: "input-search w-full",
                value: "{query}",
                placeholder: texts.get("voice:soundboard.search"),
                "aria-label": texts.get("voice:soundboard.search"),
                onmounted: move |event| async move {
                    // The keyboard of a screen would cover what there is.
                    if !layout.is_touched() {
                        crate::layers::focus(&event).await;
                    }
                },
                oninput: move |event| query.set(event.value()),
            }
        }
        if !settings.enabled {
            p { class: "text-xs text-txt-warning", {texts.get("voice:soundboard.disabled")} }
        } else if !can_play {
            p { class: "text-xs text-txt-warning", {texts.get("voice:soundboard.cannotPlay")} }
        }
        if let Some(problem) = problem() {
            p { role: "alert", class: "text-xs text-txt-danger", {problem} }
        }
        // It grows upwards. The field to search in stays where it is while less is found.
        div { class: "-mx-1 px-1 overflow-y-auto scrollbar-thin {height}",
            if is_none {
                p { class: "py-8 text-center text-sm text-txt-tertiary",
                    {
                        texts
                            .get(
                                if is_empty { "voice:soundboard.empty" } else { "voice:soundboard.noResults" },
                            )
                    }
                }
            }
            for (sounds , title , has_title) in groups {
                if !sounds.is_empty() {
                    if has_title {
                        h3 {
                            class: "mb-1.5 text-xs font-medium text-txt-tertiary",
                            class: if has_both && title == "voice:soundboard.allSounds" { "mt-3" },
                            {texts.get(title)}
                        }
                    }
                    div { class: "grid grid-cols-2 gap-1.5",
                        for sound in sounds {
                            Tile {
                                key: "{sound.id}",
                                can_play: can_play && settings.enabled
                                    && sound.duration_seconds <= settings.max_duration_seconds,
                                sound,
                                onplay: play,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Nobody knows the sounds yet, or they cannot be had.
#[component]
fn Missing(hall: Hall, problem: Option<String>) -> Element {
    let texts = use_texts();
    let board = use_board();
    rsx! {
        div { role: "status", class: "py-8 text-center text-sm text-txt-tertiary",
            if let Some(problem) = problem {
                p { class: "text-txt-danger", {problem} }
                button {
                    r#type: "button",
                    class: "mt-2 text-accent-primary touch:min-h-10",
                    onclick: move |_| board.load(hall.space),
                    {texts.get("common:actions.retry")}
                }
            } else {
                {texts.get("common:states.loading")}
            }
        }
    }
}

#[component]
fn Tile(sound: ReadSignal<Sound>, can_play: bool, onplay: Callback<Sound>) -> Element {
    let texts = use_texts();
    let board = use_board();
    let is_playing = use_memo(move || board.plays(sound.read().id))();
    let is_off = !can_play || board.is_resting();
    let shown = sound.read();
    let color = if is_playing {
        "bg-accent-primary/20"
    } else {
        "bg-tint/[0.05] enabled:hover:bg-accent-primary/15 enabled:active:bg-accent-primary/25"
    };
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            title: "{shown.name}",
            "aria-label": texts.fill("voice:soundboard.playNamed", &[("name", &shown.name)]),
            class: "min-w-0 min-h-11 flex items-center gap-2 px-2 py-1.5 rounded-lg text-left transition-colors {color}",
            class: if !can_play { "opacity-40" },
            onclick: move |_| {
                if !is_off {
                    onplay.call(sound.peek().clone());
                }
            },
            span {
                "aria-hidden": "true",
                class: "w-6 shrink-0 text-center text-lg leading-none truncate",
                "{shown.emoji}"
            }
            span {
                dir: "auto",
                class: "flex-1 min-w-0 text-xs leading-tight text-txt-primary max-h-[30px] overflow-hidden [overflow-wrap:anywhere]",
                "{shown.name}"
            }
            if is_playing {
                PlayingBars {}
            }
        }
    }
}
