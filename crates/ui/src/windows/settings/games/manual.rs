//! Games a person adds themselves.

use dioxus::prelude::*;
use veyvox_client::activity::{GameChoices, ManualGame, game_key};

use super::{About, MAIN, NameField, QUIET};
use crate::{
    activity::{Program, use_activities},
    parts::Select,
    texts::use_texts,
};

#[component]
pub(super) fn Manual(running: Vec<String>, choices: GameChoices) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let has_programs = activities.detector().is_some();
    let is_running = |game: &ManualGame| {
        let key = game_key(&game.name);
        running.iter().any(|name| game_key(name) == key)
    };
    let hint = if has_programs {
        "settings:privacy.activity.game.descriptionBound"
    } else {
        "settings:privacy.activity.game.description"
    };

    rsx! {
        div {
            About {
                title: texts.get("settings:privacy.activity.game.label"),
                hint: texts.get(hint),
            }
            New { has_programs, has_space: choices.has_space() }
            if has_programs {
                div { class: "text-xs text-txt-tertiary mt-1.5",
                    {texts.get("settings:privacy.activity.game.programHint")}
                }
            }
            if !choices.manual().is_empty() {
                div { role: "list", class: "mt-2 space-y-1",
                    for game in choices.manual().iter().cloned() {
                        Added {
                            key: "{game_key(&game.name)}",
                            is_running: is_running(&game),
                            game,
                        }
                    }
                }
            }
        }
    }
}

/// The name a field has once somebody chooses a program: that of the program, unless they
/// wrote one themselves.
fn suggested(written: &str, before: Option<&Program>, chosen: Option<&Program>) -> Option<String> {
    let is_own = !written.trim().is_empty() && before.is_none_or(|before| before.label != written);
    chosen
        .filter(|_| !is_own)
        .map(|chosen| chosen.label.clone())
}

#[component]
fn New(has_programs: bool, has_space: bool) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let mut name = use_signal(String::new);
    let mut program = use_signal(|| None::<String>);
    let mut programs = use_signal(Vec::<Program>::new);
    let look = use_callback(move |()| {
        let Some(detector) = activities.detector() else {
            return;
        };
        spawn(async move { programs.set(detector.programs().await) });
    });
    use_hook(|| look.call(()));

    let can_add = has_space && !name.read().trim().is_empty();
    let add = use_callback(move |()| {
        if !can_add {
            return;
        }
        activities.choose(|choices| choices.add(&name.peek(), program.peek().as_deref()));
        name.set(String::new());
        program.set(None);
    });
    let choose = move |chosen: Option<String>| {
        let programs = programs.peek();
        let known = |process: &Option<String>| {
            let process = process.as_ref()?;
            programs.iter().find(|program| program.process == *process)
        };
        let suggested = suggested(&name.peek(), known(&program.peek()), known(&chosen));
        program.set(chosen);
        if let Some(suggested) = suggested {
            name.set(suggested);
        }
    };
    let none = texts.get("settings:privacy.activity.game.programPlaceholder");
    let known = programs.read();
    let all = known
        .iter()
        .map(|program| (Some(program.process.clone()), program.label.clone()));

    rsx! {
        div { class: "flex items-center gap-2 mt-2",
            if has_programs {
                div {
                    class: "w-1/3 min-w-0",
                    // Somebody opens the list, maybe because they started the game just now.
                    onmousedown: move |_| look.call(()),
                    Select {
                        value: program(),
                        choices: [(None, none)].into_iter().chain(all).collect::<Vec<_>>(),
                        name: texts.get("settings:privacy.activity.game.programLabel"),
                        class: "input-standard w-full min-w-0 px-2 py-1.5 text-sm",
                        onchange: choose,
                    }
                }
            }
            NameField {
                text: name(),
                name: texts.get("settings:privacy.activity.game.label"),
                placeholder: texts.get("settings:privacy.activity.game.placeholder"),
                onchange: move |text| name.set(text),
                ondone: add,
            }
            button {
                r#type: "button",
                class: MAIN,
                disabled: !can_add,
                onclick: move |_| add.call(()),
                {texts.get("settings:privacy.activity.game.add")}
            }
        }
    }
}

/// A game somebody added, to change its name or remove it.
#[component]
fn Added(game: ManualGame, is_running: bool) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let mut draft = use_signal(|| None::<String>);
    let ManualGame { name, process } = game;
    let text = draft().unwrap_or_else(|| name.clone());
    let is_new = !text.trim().is_empty() && text.trim() != name;
    let status = match process {
        None => texts.get("settings:privacy.activity.game.statusName"),
        Some(_) if is_running => texts.get("settings:privacy.activity.game.statusRunning"),
        Some(program) => {
            let program = [("program", &program as &dyn std::fmt::Display)];
            texts.fill("settings:privacy.activity.game.statusWaiting", &program)
        }
    };
    let label = texts.fill(
        "settings:privacy.activity.game.manualNameLabel",
        &[("name", &name)],
    );
    let known = name.clone();
    let save = use_callback(move |()| {
        if is_new {
            activities
                .choose(|choices| choices.rename_manual(&known, &draft.take().unwrap_or_default()));
        }
    });

    rsx! {
        div { role: "listitem", class: "space-y-1",
            div { class: "flex items-center gap-2",
                NameField {
                    text,
                    name: label,
                    onchange: move |text| draft.set(Some(text)),
                    ondone: save,
                }
                button {
                    r#type: "button",
                    class: MAIN,
                    disabled: !is_new,
                    onclick: move |_| save.call(()),
                    {texts.get("settings:privacy.activity.game.save")}
                }
                button {
                    r#type: "button",
                    class: QUIET,
                    onclick: move |_| activities.remove(&name),
                    {texts.get("settings:privacy.activity.game.remove")}
                }
            }
            div { class: "text-[11px] text-txt-tertiary", {status} }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::nothing_written("", None, Some("Chess"))]
    #[case::own_name("My game", None, None)]
    #[case::name_of_the_one_before("Tetris", Some("Tetris"), Some("Chess"))]
    #[case::changed_since("Tetris 2", Some("Tetris"), None)]
    fn a_program_gives_its_name_unless_there_is_another(
        #[case] written: &str,
        #[case] before: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let program = |label: &str| Program {
            label: label.to_owned(),
            process: format!("{label}.exe"),
        };

        let before = before.map(program);
        let name = suggested(written, before.as_ref(), Some(&program("Chess")));
        assert_eq!(name.as_deref(), expected);
    }
}
