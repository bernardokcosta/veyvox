//! All sounds of a space, to play them in a call or to look after them.

use dioxus::prelude::*;
use veyvox_client::{api::Answer, files::Outbound};
use veyvox_domain::{
    ids::{ItemId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::soundboard::{Sound, SoundLabel, Soundboard};

use super::{
    board::{Hall, use_board},
    card::{Card, InCall},
    kept::Shortcut,
    marks::{PLUS, SEARCH, UPLOAD, Volume},
    upload::Upload,
};
use crate::{
    account::use_view, layers::use_held, layout::use_layout, parts::Icon, tasks::Keeper,
    texts::use_texts,
};

/// What is done to a sound for everybody.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Change {
    Relabel {
        sound: ItemId,
        label: SoundLabel,
        ondone: Callback<()>,
    },
    Remove(ItemId),
}

/// Another number is another sound that is made, with nothing left of the last one.
#[derive(Debug, Clone, PartialEq, Default)]
struct Adding {
    number: u32,
    file: Option<Outbound>,
}

/// With a `hall` it is in the window for calls and scrolls by itself. Without one it is a
/// part of the settings of the space, where nothing can be played.
#[component]
pub(crate) fn SoundLibrary(space: SpaceId, #[props(default)] hall: Option<Hall>) -> Element {
    let texts = use_texts();
    let board = use_board();
    use_hook(|| board.load(space));
    let entry = board.entry(space);
    match entry.board {
        Some(known) => rsx! {
            Known { space, hall, known }
        },
        None => rsx! {
            div { role: "status", class: "py-6 space-y-3 text-txt-tertiary",
                if let Some(problem) = entry.problem {
                    p { class: "text-txt-danger", {problem} }
                    button {
                        r#type: "button",
                        class: "text-accent-primary touch:min-h-10",
                        onclick: move |_| board.load(space),
                        {texts.get("common:actions.retry")}
                    }
                } else {
                    {texts.get("common:states.loading")}
                }
            }
        },
    }
}

#[component]
fn Known(space: SpaceId, hall: Option<Hall>, known: Soundboard) -> Element {
    let is_pocket = use_layout().is_pocket();
    let texts = use_texts();
    let board = use_board();
    let held = use_held();
    let keeper = use_hook(Keeper::here);
    let mut query = use_signal(String::new);
    let mut only_favorites = use_signal(|| false);
    let mut adding = use_signal(|| None::<Adding>);
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let (me, rights) = use_view(move |world| {
        let rights = world.space(space).map(|it| it.my_permissions);
        (Some(world.me().id), rights.unwrap_or(Permissions::empty()))
    })
    .unwrap_or((None, Permissions::empty()));
    let can_play = use_memo(move || board.plays_in().is_some())();
    let settings = known.settings;
    let is_manager = rights.contains(Permissions::MANAGE_SPACE);
    let can_add = settings.enabled
        && (is_manager
            || settings.allow_member_uploads && rights.contains(Permissions::ATTACH_FILES));
    let count = known.sounds.len() as u64;
    let is_full = i64::try_from(count).is_ok_and(|count| count >= settings.max_sounds);
    let takes_files = can_add && !is_full;

    let mut begin = move |file: Option<Outbound>| {
        problem.set(None);
        let number = adding.peek().as_ref().map_or(0, |it| it.number + 1);
        adding.set(Some(Adding { number, file }));
    };
    let refused = use_callback(move |why| problem.set(Some(why)));
    let play = use_callback(move |sound: Sound| {
        problem.set(None);
        if let Some(hall) = hall {
            board.play(hall, &sound, refused);
        }
    });
    let change = use_callback(move |change: Change| {
        let Some(api) = board.api() else {
            return;
        };
        if is_busy() {
            return;
        }
        is_busy.set(true);
        problem.set(None);
        keeper.spawn(async move {
            let answer: Answer<()> = match &change {
                Change::Relabel { sound, label, .. } => {
                    api.relabel_sound(space, *sound, label).await.map(|_| ())
                }
                Change::Remove(sound) => api.remove_sound(space, *sound).await,
            };
            is_busy.set(false);
            match (answer, change) {
                (Ok(()), Change::Relabel { ondone, .. }) => {
                    ondone.call(());
                    board.load(space);
                }
                (Ok(()), Change::Remove(sound)) => {
                    board.keep(|kept| kept.forget(space, sound));
                    board.load(space);
                }
                (Err(failure), _) => problem.set(Some(texts.failure(&failure))),
            }
        });
    });
    let bind = use_callback(move |(sound, shortcut): (ItemId, Option<Shortcut>)| {
        let is_taken = shortcut
            .as_ref()
            .is_some_and(|shortcut| board.is_taken(space, sound, shortcut));
        if is_taken {
            problem.set(Some(texts.get("voice:soundboard.shortcutConflict")));
            return false;
        }
        problem.set(None);
        board.keep(|kept| kept.set_shortcut(space, sound, shortcut));
        true
    });

    let is_empty = known.sounds.is_empty();
    let has_term = !query.read().trim().is_empty();
    let shown: Vec<Sound> = {
        let term = query.read().trim().to_lowercase();
        let kept = board.kept();
        let kept = kept.read();
        let is_wanted = |sound: &Sound| {
            sound.name.to_lowercase().contains(&term)
                && (!only_favorites() || kept.is_favorite(space, sound.id))
        };
        known.sounds.into_iter().filter(is_wanted).collect()
    };
    let nothing = if is_empty {
        "voice:soundboard.empty"
    } else if has_term {
        "voice:soundboard.noResults"
    } else {
        "voice:soundboard.noFavorites"
    };
    let limit = texts.fill(
        "voice:soundboard.limit",
        &[("max", &texts.hundredths(settings.max_duration_seconds))],
    );
    let most = u64::try_from(settings.max_sounds).unwrap_or_default();
    rsx! {
        div {
            class: "relative flex-1 min-h-0 flex flex-col gap-3",
            ondragenter: move |event| {
                if takes_files {
                    held.enter(&event);
                }
            },
            ondragover: move |event| {
                if takes_files {
                    held.over(&event);
                }
            },
            ondragleave: move |_| held.leave(),
            ondrop: move |event| {
                if takes_files && let Some(file) = held.drop(&event).into_iter().next() {
                    begin(Some(file));
                }
            },
            for Adding { number , file } in adding() {
                Upload {
                    key: "{number}",
                    space,
                    most: settings.max_duration_seconds,
                    file,
                    oncancel: move |()| adding.set(None),
                    ondone: move |()| {
                        adding.set(None);
                        board.load(space);
                    },
                }
            }
            if adding.read().is_none() {
                if hall.is_none() {
                    p { class: "text-sm text-txt-tertiary", {texts.get("voice:soundboard.manageDescription")} }
                }
                if !settings.enabled {
                    Note { text: texts.get("voice:soundboard.disabled") }
                } else if hall.is_some() && !can_play {
                    Note { text: texts.get("voice:soundboard.cannotPlay") }
                }
                div { class: "flex items-center gap-2",
                    div { class: "relative flex-1 min-w-0",
                        span { class: "absolute left-2.5 inset-y-0 z-[1] flex items-center text-txt-tertiary pointer-events-none",
                            Icon { shape: SEARCH, size: 16 }
                        }
                        input {
                            r#type: "search",
                            class: "input-search w-full h-9 !pl-8 touch:h-10",
                            value: "{query}",
                            placeholder: texts.get("voice:soundboard.search"),
                            "aria-label": texts.get("voice:soundboard.search"),
                            oninput: move |event| query.set(event.value()),
                        }
                    }
                    if can_add {
                        button {
                            r#type: "button",
                            disabled: is_full,
                            class: "shrink-0 flex items-center gap-1.5 px-3 h-9 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-medium transition-colors disabled:opacity-40 touch:h-10",
                            onclick: move |_| begin(None),
                            Icon { shape: PLUS, size: 18 }
                            {texts.get("voice:soundboard.add")}
                        }
                    }
                }
                div { class: "flex flex-wrap items-center justify-between gap-x-3 gap-y-1",
                    div { class: "flex items-center gap-1",
                        for (is_favorites , title) in [
                            (false, "voice:soundboard.allSounds"),
                            (true, "voice:soundboard.favorites"),
                        ] {
                            button {
                                key: "{title}",
                                r#type: "button",
                                "aria-pressed": "{only_favorites() == is_favorites}",
                                class: "rounded-md px-3 py-1 text-[13px] font-medium transition-colors touch:min-h-10",
                                class: if only_favorites() == is_favorites { "bg-interactive-selected text-txt-primary" } else { "text-txt-tertiary hover:bg-interactive-hover hover:text-txt-secondary" },
                                onclick: move |_| only_favorites.set(is_favorites),
                                {texts.get(title)}
                            }
                        }
                    }
                    p { class: "text-xs text-txt-tertiary tabular-nums",
                        span { class: if is_full { "text-txt-warning" }, "{texts.number(count)} / {texts.number(most)}" }
                        " · {limit}"
                    }
                }
                if let Some(problem) = problem() {
                    p { role: "alert", class: "text-sm text-txt-danger", {problem} }
                }
                div { class: "flex-1 min-h-0 -mx-1 px-1 py-0.5 overflow-y-auto scrollbar-thin",
                    if shown.is_empty() {
                        div { class: "py-12 flex flex-col items-center gap-2 text-center text-txt-tertiary",
                            if is_empty && can_add {
                                Icon { shape: UPLOAD, size: 28 }
                            }
                            p { class: "text-sm", {texts.get(nothing)} }
                        }
                    } else {
                        div { class: "card-grid !gap-2",
                            for sound in shown {
                                Card {
                                    key: "{sound.id}",
                                    call: hall
                                        .map(|hall| InCall {
                                            hall,
                                            can_play: can_play && settings.enabled
                                                && sound.duration_seconds <= settings.max_duration_seconds,
                                        }),
                                    is_too_long: sound.duration_seconds > settings.max_duration_seconds,
                                    can_manage: is_manager || Some(sound.uploader_id) == me,
                                    is_busy: is_busy(),
                                    sound,
                                    onplay: play,
                                    onchange: change,
                                    onbind: bind,
                                }
                            }
                        }
                    }
                }
                if hall.is_some() {
                    div { class: "border-t border-tint/[0.06] pt-3 space-y-2",
                        Volume {}
                        // A phone has no keys to press.
                        if !is_pocket {
                            p { class: "text-xs text-txt-tertiary", {texts.get("voice:soundboard.shortcutHint")} }
                        }
                    }
                }
            }
            if held.is_over() {
                div { class: "drop-scrim absolute inset-0 z-10 flex items-center justify-center rounded-xl border-2 border-dashed border-accent-primary/50 pointer-events-none",
                    span { class: "glass-bubble flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium text-txt-primary",
                        Icon { shape: UPLOAD, size: 18 }
                        {texts.get("voice:soundboard.dropToAdd")}
                    }
                }
            }
        }
    }
}

#[component]
fn Note(text: String) -> Element {
    rsx! {
        p { class: "rounded-lg bg-accent-amber/10 px-3 py-2 text-sm text-txt-warning", {text} }
    }
}
