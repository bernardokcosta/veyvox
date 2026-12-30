//! All games in the order others see them, and which they do not see.

use dioxus::prelude::*;
use veyvox_client::activity::{GameChoices, game_key, move_by, move_to};

use super::{About, QUIET};
use crate::{
    activity::use_activities,
    layers::{Over, Sorted, Sorting, use_row, use_sorting},
    parts::Drawn,
    texts::use_texts,
};

/// A game in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    key: String,
    name: String,
    is_running: bool,
    is_hidden: bool,
}

/// Every game a person can say something about: those that run, those they added, and
/// those they hid some time.
fn rows(running: &[String], choices: &GameChoices) -> Vec<Row> {
    let manual = choices.manual().iter().map(|game| &game.name);
    let mut names = Vec::<(String, &String)>::new();
    for name in running.iter().chain(manual) {
        let key = game_key(name);
        match names.iter_mut().find(|(known, _)| *known == key) {
            Some((_, known)) => *known = name,
            None => names.push((key, name)),
        }
    }
    for key in choices.hidden() {
        if !names.iter().any(|(known, _)| known == key) {
            names.push((key.clone(), key));
        }
    }

    let is_running = |key: &str| running.iter().any(|name| game_key(name) == key);
    let keys = names.iter().map(|(key, _)| key.clone()).collect();
    let row = |key: String| {
        let (_, name) = names.iter().find(|(known, _)| *known == key)?;
        Some(Row {
            name: (*name).clone(),
            is_running: is_running(&key),
            is_hidden: choices.is_hidden(&key),
            key,
        })
    };
    choices.ordered(keys).into_iter().filter_map(row).collect()
}

#[component]
pub(super) fn Order(running: Vec<String>, choices: GameChoices) -> Element {
    let texts = use_texts();
    let activities = use_activities();
    let rows = rows(&running, &choices);
    let keys: Vec<_> = rows.iter().map(|row| row.key.clone()).collect();
    let keys = use_memo(use_reactive!(|keys| keys));
    let change = use_callback(move |change: Change| {
        let mut keys = keys.peek().clone();
        change.apply(&mut keys);
        activities.choose(|choices| choices.set_order(&keys));
    });
    let sorting = use_sorting(
        |over: Over<usize>| (over.row != over.held).then_some(over),
        move |(from, over): (usize, Over<usize>)| change.call(Change::Drop { from, to: over.row }),
    );
    if rows.is_empty() {
        return rsx! {};
    }

    let last = rows.len() - 1;
    rsx! {
        div {
            About {
                title: texts.get("settings:privacy.activity.game.gamesLabel"),
                hint: texts.get("settings:privacy.activity.game.gamesDescription"),
            }
            div {
                role: "list",
                class: "mt-2 space-y-1",
                onmousemove: move |event| sorting.follow(&event),
                // Where a row is belongs to its place, whichever game is there.
                for (index , row) in rows.into_iter().enumerate() {
                    GameRow {
                        key: "{index}",
                        index,
                        row,
                        is_first: index == 0,
                        is_last: index == last,
                        sorting,
                        onchange: change,
                    }
                }
            }
            Sorted { sorting }
        }
    }
}

/// What somebody does to the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Up(usize),
    Down(usize),
    /// A game is dropped on another.
    Drop {
        from: usize,
        to: usize,
    },
}

impl Change {
    fn apply(self, keys: &mut Vec<String>) {
        let key = |index: usize| keys.get(index).cloned().unwrap_or_default();
        match self {
            Self::Up(index) => {
                let key = key(index);
                move_by(keys, &key, false);
            }
            Self::Down(index) => {
                let key = key(index);
                move_by(keys, &key, true);
            }
            Self::Drop { from, to } => {
                let (from, to) = (key(from), key(to));
                move_to(keys, &from, &to);
            }
        }
    }
}

#[component]
fn GameRow(
    index: usize,
    row: Row,
    is_first: bool,
    is_last: bool,
    sorting: Sorting<usize, Over<usize>>,
    onchange: Callback<Change>,
) -> Element {
    /// Three dots, one above the other.
    const HANDLE: &str = "M12 5h.01M12 12h.01M12 19h.01";
    const STEP: &str = "w-6 h-6 flex items-center justify-center rounded text-txt-tertiary hover:text-txt-primary hover:bg-tint/[0.06] transition-colors disabled:opacity-30 disabled:pointer-events-none touch:h-9 touch:w-9";
    let texts = use_texts();
    let activities = use_activities();
    let place = use_row(sorting, index);
    let Row {
        name,
        is_running,
        is_hidden,
        ..
    } = row;
    let named = |key: &str| {
        texts.fill(
            &format!("settings:privacy.activity.game.{key}"),
            &[("name", &name)],
        )
    };
    // The line is where the game goes: below this one if it comes from above.
    let line = sorting
        .target()
        .filter(|over| over.row == index)
        .map(|over| over.held < index);
    let (visibility, long, short) = if is_hidden {
        ("text-txt-tertiary line-through", "showGame", "show")
    } else {
        ("text-txt-primary", "hideGame", "hide")
    };
    let game = name.clone();

    rsx! {
        div {
            role: "listitem",
            class: "relative flex items-center gap-2 rounded",
            class: if sorting.is_held(index) { "opacity-40" },
            onmounted: move |event| place.call(event),
            if let Some(is_below) = line {
                div {
                    class: "absolute left-0 right-0 h-[2px] bg-accent-primary",
                    class: if is_below { "-bottom-[2px]" } else { "-top-[2px]" },
                }
            }
            span {
                role: "img",
                "aria-label": named("dragHandle"),
                title: named("dragHandle"),
                class: "shrink-0 w-4 flex justify-center text-txt-tertiary hover:text-txt-primary cursor-grab select-none",
                onmousedown: move |event| {
                    // Else the text of the page is selected.
                    event.prevent_default();
                    sorting.press(index, &event);
                },
                Drawn { shape: HANDLE, size: 14, line: 2.5 }
            }
            span {
                class: "w-1.5 h-1.5 rounded-full shrink-0",
                class: if is_running { "bg-accent-mint" } else { "bg-tint/[0.15]" },
                "aria-hidden": "true",
            }
            span {
                class: "flex-1 min-w-0 truncate text-sm {visibility}",
                title: name.clone(),
                {name.clone()}
            }
            button {
                r#type: "button",
                class: STEP,
                disabled: is_first,
                "aria-label": named("moveUp"),
                onclick: move |_| onchange.call(Change::Up(index)),
                "↑"
            }
            button {
                r#type: "button",
                class: STEP,
                disabled: is_last,
                "aria-label": named("moveDown"),
                onclick: move |_| onchange.call(Change::Down(index)),
                "↓"
            }
            button {
                r#type: "button",
                class: "{QUIET} w-16 text-right",
                "aria-label": named(long),
                onclick: move |_| activities.choose(|choices| choices.hide(&game, !is_hidden)),
                {named(short)}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn strings(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn every_game_is_there_once_in_its_order() {
        let mut choices = GameChoices::default();
        choices.add("Mine", None);
        choices.add("chess", Some("chess.exe"));
        choices.hide("Old", true);
        choices.hide("Mine", true);
        choices.set_order(&strings(&["old", "chess"]));

        let rows = rows(&strings(&["Tetris", "Chess"]), &choices);
        let rows: Vec<_> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.is_running, row.is_hidden))
            .collect();
        let expected = [
            ("old", false, true),
            ("chess", true, false),
            ("Tetris", true, false),
            ("Mine", false, true),
        ];
        assert_eq!(rows, expected);
    }

    #[rstest]
    #[case::up(Change::Up(1), &["b", "a", "c"])]
    #[case::down(Change::Down(1), &["a", "c", "b"])]
    #[case::dropped(Change::Drop { from: 0, to: 2 }, &["b", "c", "a"])]
    #[case::gone_meanwhile(Change::Drop { from: 7, to: 0 }, &["a", "b", "c"])]
    fn games_move(#[case] change: Change, #[case] expected: &[&str]) {
        let mut keys = strings(&["a", "b", "c"]);
        change.apply(&mut keys);

        assert_eq!(keys, expected);
    }
}
