//! A sound with everything that can be done with it.

use dioxus::prelude::*;
use veyvox_domain::ids::ItemId;
use veyvox_protocol::soundboard::{MAX_SOUND_NAME, Sound, SoundLabel};

use super::{
    board::{Hall, use_board},
    icon::IconField,
    kept::Shortcut,
    library::Change,
    marks::{BIN, CROSS, FULL_STAR, LISTEN, PENCIL, PLAY, PlayingBars, STAR, STOP},
};
use crate::{
    calls::use_choosing_keys,
    layout::use_layout,
    parts::{Icon, TextField},
    texts::use_texts,
};

const QUIET: &str = "h-8 px-2.5 rounded-lg text-txt-secondary hover:bg-interactive-hover disabled:opacity-40 touch:h-10";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    View,
    Edit,
    Delete,
}

/// What the call has to do with it, if there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InCall {
    pub(super) hall: Hall,
    pub(super) can_play: bool,
}

#[component]
pub(super) fn Card(
    sound: ReadSignal<Sound>,
    call: Option<InCall>,
    is_too_long: bool,
    can_manage: bool,
    is_busy: bool,
    onplay: Callback<Sound>,
    onchange: Callback<Change>,
    onbind: Callback<(ItemId, Option<Shortcut>), bool>,
) -> Element {
    let is_pocket = use_layout().is_pocket();
    let texts = use_texts();
    let board = use_board();
    let mut mode = use_signal(|| Mode::View);
    let is_playing = use_memo(move || board.plays(sound.read().id))();
    let shown = sound.read();
    let (space, id) = (shown.space_id, shown.id);
    let (is_favorite, shortcut) = {
        let kept = board.kept();
        let kept = kept.read();
        (
            kept.is_favorite(space, id),
            kept.shortcut(space, id).cloned(),
        )
    };
    if mode() == Mode::Edit && can_manage {
        return rsx! {
            div { class: "min-w-0 rounded-xl border border-accent-primary/40 bg-surface-channel p-2",
                Edit { sound, is_busy, onchange, onclose: move |()| mode.set(Mode::View) }
            }
        };
    }
    let named = |key: &str| texts.fill(key, &[("name", &shown.name)]);
    let length = texts.fill(
        "voice:soundboard.selection",
        &[("duration", &texts.hundredths(shown.duration_seconds))],
    );
    let is_waiting = board.is_resting();
    let frame = if call.is_some() && is_playing {
        "border-accent-primary/40 bg-accent-primary/10"
    } else {
        "border-tint/[0.06] bg-surface-channel"
    };
    let summary = rsx! {
        span {
            "aria-hidden": "true",
            class: "w-11 h-11 shrink-0 flex items-center justify-center rounded-lg bg-tint/[0.06] text-2xl leading-none overflow-hidden",
            "{shown.emoji}"
        }
        div { class: "flex-1 min-w-0",
            div {
                dir: "auto",
                class: "truncate text-sm font-medium text-txt-primary",
                title: "{shown.name}",
                "{shown.name}"
            }
            div { class: "truncate text-xs text-txt-tertiary", {length} }
        }
    };
    rsx! {
        div { class: "min-w-0 rounded-xl border p-2 transition-colors {frame}",
            if let Some(InCall { can_play, .. }) = call {
                button {
                    r#type: "button",
                    disabled: !can_play || is_waiting,
                    "aria-label": named("voice:soundboard.playNamed"),
                    class: "group w-full flex items-center gap-3 p-1 rounded-lg text-left transition-colors enabled:hover:bg-interactive-hover",
                    class: if !can_play { "opacity-60" },
                    onclick: move |_| {
                        if can_play && !is_waiting {
                            onplay.call(sound.peek().clone());
                        }
                    },
                    {summary}
                    span { class: "w-6 mr-1 shrink-0 flex justify-center text-txt-faint group-hover:text-accent-primary transition-colors",
                        if is_playing {
                            PlayingBars {}
                        } else {
                            Icon { shape: PLAY, size: 20 }
                        }
                    }
                }
            } else {
                div { class: "flex items-center gap-3 p-1", {summary} }
            }
            if is_too_long {
                p { class: "px-1 pt-1 text-xs text-txt-warning", {texts.get("voice:soundboard.overLimit")} }
            }
            if mode() == Mode::Delete && can_manage {
                div { class: "mt-1 min-h-8 flex flex-wrap items-center gap-x-1 px-1 text-xs",
                    p { class: "flex-1 min-w-[8rem] text-txt-secondary",
                        {texts.get("voice:soundboard.deleteConfirm")}
                    }
                    button {
                        r#type: "button",
                        disabled: is_busy,
                        class: QUIET,
                        onclick: move |_| mode.set(Mode::View),
                        {texts.get("common:actions.cancel")}
                    }
                    button {
                        r#type: "button",
                        disabled: is_busy,
                        class: "h-8 px-2.5 rounded-lg font-medium text-txt-danger bg-accent-rose/15 hover:bg-accent-rose/25 disabled:opacity-40 touch:h-10",
                        onclick: move |_| onchange.call(Change::Remove(id)),
                        {texts.get("common:actions.delete")}
                    }
                }
            } else {
                div { class: "mt-1 flex items-center gap-0.5",
                    div { class: "flex-1 min-w-0",
                        if call.is_some() && !is_pocket {
                            ShortcutField { name: shown.name.clone(), shortcut, onchange: move |next| onbind.call((id, next)) }
                        }
                    }
                    if let Some(InCall { hall, .. }) = call {
                        Act {
                            shape: if is_playing { STOP } else { LISTEN },
                            name: if is_playing { texts.get("voice:soundboard.stop") } else { named("voice:soundboard.previewNamed") },
                            onclick: move |()| {
                                if is_playing {
                                    board.stop();
                                } else {
                                    board.hear(hall, sound.peek().clone());
                                }
                            },
                        }
                    }
                    Act {
                        shape: if is_favorite { FULL_STAR } else { STAR },
                        name: named(
                            if is_favorite { "voice:soundboard.favoriteRemove" } else { "voice:soundboard.favoriteAdd" },
                        ),
                        is_pressed: is_favorite,
                        onclick: move |()| board.keep(|kept| kept.toggle_favorite(space, id)),
                    }
                    if can_manage {
                        Act {
                            shape: PENCIL,
                            name: named("voice:soundboard.editNamed"),
                            onclick: move |()| mode.set(Mode::Edit),
                        }
                        Act {
                            shape: BIN,
                            name: named("voice:soundboard.deleteNamed"),
                            is_dangerous: true,
                            onclick: move |()| mode.set(Mode::Delete),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Act(
    shape: &'static str,
    name: String,
    #[props(default)] is_pressed: bool,
    #[props(default)] is_dangerous: bool,
    onclick: Callback<()>,
) -> Element {
    let color = match (is_pressed, is_dangerous) {
        (true, _) => "text-accent-primary",
        (false, true) => "text-txt-tertiary hover:text-txt-danger",
        (false, false) => "text-txt-tertiary hover:text-txt-primary",
    };
    rsx! {
        button {
            r#type: "button",
            title: name,
            "aria-pressed": "{is_pressed}",
            class: "w-8 h-8 shrink-0 flex items-center justify-center rounded-lg transition-colors hover:bg-interactive-hover {color} touch:w-10 touch:h-10",
            onclick: move |_| onclick.call(()),
            Icon { shape, size: 18 }
        }
    }
}

/// Its name and emoji.
#[component]
fn Edit(
    sound: ReadSignal<Sound>,
    is_busy: bool,
    onchange: Callback<Change>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut name = use_signal(|| sound.peek().name.clone());
    let mut emoji = use_signal(|| sound.peek().emoji.clone());
    let save = use_callback(move |()| {
        let label = SoundLabel {
            name: name.peek().trim().to_owned(),
            emoji: emoji.peek().clone(),
        };
        if label.name.is_empty() || is_busy {
            return;
        }
        let sound = sound.peek();
        if label.name == sound.name && label.emoji == sound.emoji {
            onclose.call(());
        } else {
            onchange.call(Change::Relabel {
                sound: sound.id,
                label,
                ondone: onclose,
            });
        }
    });
    rsx! {
        div {
            onkeydown: move |event| {
                if event.key() == Key::Named(NamedKey::Escape) {
                    // The window would close.
                    event.prevent_default();
                    event.stop_propagation();
                    if !is_busy {
                        onclose.call(());
                    }
                }
            },
            div { class: "flex items-center gap-3 p-1",
                IconField { emoji: emoji(), is_off_limits: is_busy, is_small: true, onchange: move |next| emoji.set(next) }
                TextField {
                    text: name(),
                    most: MAX_SOUND_NAME,
                    name: texts.get("voice:soundboard.name"),
                    is_off_limits: is_busy,
                    class: "input-standard flex-1 min-w-0 h-9 touch:h-10",
                    onchange: move |next| name.set(next),
                    onkeydown: move |event: KeyboardEvent| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            save.call(());
                        }
                    },
                }
            }
            div { class: "mt-1 flex justify-end gap-1 text-xs",
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: QUIET,
                    onclick: move |_| onclose.call(()),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: is_busy || name.read().trim().is_empty(),
                    class: "h-8 px-3 rounded-lg font-medium bg-accent-primary enabled:hover:bg-accent-primary-hover text-white transition-colors disabled:opacity-40 touch:h-10",
                    onclick: move |_| save.call(()),
                    {texts.get("common:actions.save")}
                }
            }
        }
    }
}

/// Takes the next keys that are pressed in it.
#[component]
fn ShortcutField(
    name: String,
    shortcut: Option<Shortcut>,
    /// Says whether they were taken.
    onchange: Callback<Option<Shortcut>, bool>,
) -> Element {
    let texts = use_texts();
    let mut is_recording = use_signal(|| false);
    use_choosing_keys(is_recording());
    let press = move |event: KeyboardEvent| {
        if !is_recording() {
            return;
        }
        event.stop_propagation();
        if event.key() != Key::Named(NamedKey::Tab) {
            event.prevent_default();
        }
        match event.key() {
            Key::Named(NamedKey::Tab | NamedKey::Escape) => is_recording.set(false),
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                onchange.call(None);
            }
            _ => {
                if let Some(shortcut) = Shortcut::of(&event)
                    && onchange.call(Some(shortcut))
                {
                    is_recording.set(false);
                }
            }
        }
    };
    let has_one = shortcut.is_some() && !is_recording();
    let label = match &shortcut {
        _ if is_recording() => texts.get("voice:soundboard.pressKey"),
        Some(shortcut) => shortcut.label(),
        None => texts.get("voice:soundboard.shortcut"),
    };
    let color = if is_recording() {
        "bg-surface-input ring-1 ring-accent-primary text-txt-secondary"
    } else if has_one {
        "hover:bg-interactive-hover text-txt-secondary"
    } else {
        "hover:bg-interactive-hover text-txt-tertiary"
    };
    rsx! {
        div { class: "flex items-center",
            button {
                r#type: "button",
                "aria-label": texts.fill("voice:soundboard.shortcutNamed", &[("name", &name)]),
                class: "min-w-0 w-full h-8 px-2 rounded-lg text-xs text-left truncate transition-colors {color} touch:h-10",
                onclick: move |_| is_recording.set(true),
                onblur: move |_| is_recording.set(false),
                onkeydown: press,
                {label}
            }
            if has_one {
                button {
                    r#type: "button",
                    title: texts.get("voice:soundboard.clearShortcut"),
                    class: "w-7 h-8 shrink-0 flex items-center justify-center rounded-lg text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover touch:w-10 touch:h-10",
                    onclick: move |_| {
                        onchange.call(None);
                    },
                    Icon { shape: CROSS, size: 12 }
                }
            }
        }
    }
}
