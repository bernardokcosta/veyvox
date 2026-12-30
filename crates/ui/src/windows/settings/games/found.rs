//! What the computer found: programs nobody knows, and games to call something else.

use dioxus::prelude::*;
use veyvox_client::activity::{GameChoices, game_key};

use super::{About, MAIN, NameField, QUIET};
use crate::{
    activity::{Program, use_activities},
    texts::use_texts,
};

/// Programs that could be a game, which one click makes one.
#[component]
pub(super) fn Unknown(programs: Vec<Program>, choices: GameChoices) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let is_known = |program: &Program| {
        let process = program.process.to_lowercase();
        choices
            .bound()
            .any(|(_, known)| known.to_lowercase() == process)
    };
    let programs: Vec<_> = programs
        .into_iter()
        .filter(|program| !is_known(program))
        .collect();
    if programs.is_empty() {
        return rsx! {};
    }

    rsx! {
        div {
            About {
                title: texts.get("settings:privacy.activity.game.unknownLabel"),
                hint: texts.get("settings:privacy.activity.game.unknownDescription"),
            }
            div { role: "list", class: "mt-2 space-y-1.5",
                for Program { label , process } in programs {
                    div {
                        key: "{process}",
                        role: "listitem",
                        class: "flex items-center justify-between gap-3",
                        span {
                            class: "text-xs text-txt-secondary truncate",
                            title: process.clone(),
                            {label.clone()}
                        }
                        button {
                            r#type: "button",
                            class: MAIN,
                            onclick: move |_| activities.choose(|choices| choices.add(&label, Some(&process))),
                            {texts.get("settings:privacy.activity.game.unknownUse")}
                        }
                    }
                }
            }
        }
    }
}

/// Games that run, but for those somebody added: those have the name they gave them.
#[component]
pub(super) fn Detected(running: Vec<String>, choices: GameChoices) -> Element {
    let texts = use_texts();
    let games: Vec<_> = running
        .into_iter()
        .filter(|name| !choices.is_manual(name))
        .collect();
    if games.is_empty() {
        return rsx! {};
    }

    rsx! {
        div {
            About {
                title: texts.get("settings:privacy.activity.game.detectedLabel"),
                hint: texts.get("settings:privacy.activity.game.detectedDescription"),
            }
            div { class: "space-y-2 mt-2",
                for game in games {
                    Rename {
                        key: "{game_key(&game)}",
                        shown: choices.name_for(&game).map(str::to_owned),
                        game,
                    }
                }
            }
        }
    }
}

#[component]
fn Rename(game: String, #[props(!optional)] shown: Option<String>) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let mut draft = use_signal(|| None::<String>);
    // Somebody can take the name back below, and then it is not in the field any more.
    use_effect(use_reactive!(|shown| {
        if shown.is_none() {
            draft.set(None);
        }
    }));
    let text = draft().or_else(|| shown.clone()).unwrap_or_default();
    let is_new = !text.trim().is_empty() && Some(text.trim()) != shown.as_deref();
    let can_clear = shown.is_some() || !text.is_empty();
    let label = texts.fill(
        "settings:privacy.activity.game.renameLabel",
        &[("name", &game)],
    );
    let known = game.clone();
    let save = use_callback(move |()| {
        if is_new {
            activities.choose(|choices| choices.rename(&known, draft.take().as_deref()));
        }
    });
    let known = game.clone();

    rsx! {
        div { class: "flex items-center gap-2",
            span {
                class: "text-xs text-txt-secondary w-1/3 truncate",
                title: game,
                {game.clone()}
            }
            NameField {
                text,
                name: label,
                placeholder: texts.get("settings:privacy.activity.game.renamePlaceholder"),
                onchange: move |text| draft.set(Some(text)),
                ondone: save,
            }
            button {
                r#type: "button",
                class: MAIN,
                disabled: !is_new,
                onclick: move |_| save.call(()),
                {texts.get("settings:privacy.activity.game.set")}
            }
            if can_clear {
                button {
                    r#type: "button",
                    class: QUIET,
                    onclick: move |_| {
                        draft.set(None);
                        activities.choose(|choices| choices.rename(&known, None));
                    },
                    {texts.get("settings:privacy.activity.game.clearRename")}
                }
            }
        }
    }
}

/// All games with another name, by the key they are known by.
#[component]
pub(super) fn Renamed(names: Vec<(String, String)>) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    if names.is_empty() {
        return rsx! {};
    }

    rsx! {
        div {
            About { title: texts.get("settings:privacy.activity.game.renamedLabel") }
            div { role: "list", class: "mt-1.5 space-y-1",
                for (game , name) in names {
                    div {
                        key: "{game}",
                        role: "listitem",
                        class: "flex items-center justify-between gap-3 text-xs text-txt-secondary",
                        span { class: "truncate",
                            {texts.fill(
                                "settings:privacy.activity.game.renamedItem",
                                &[("detected", &game), ("chosen", &name)],
                            )}
                        }
                        button {
                            r#type: "button",
                            class: QUIET,
                            onclick: move |_| activities.choose(|choices| choices.rename(&game, None)),
                            {texts.get("settings:privacy.activity.game.restore")}
                        }
                    }
                }
            }
        }
    }
}
