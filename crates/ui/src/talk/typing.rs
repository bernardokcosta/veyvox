//! Who is writing.

use dioxus::prelude::*;

use super::{people::person, use_part};
use crate::{clock::use_seconds, texts::use_texts};

/// More people than this are not named.
const NAMED: usize = 2;
/// Stands for a name while the sentence is built, so that a long name is cut and the
/// words around it are not. No text has it.
const SLOT: char = '\u{e000}';

/// Between the line and the field.
const GAP: f64 = 4.0;

/// A line above the field while others write. Says in `room` how much it takes, so that it lies
/// over no message.
#[component]
pub(super) fn Typing(room: Signal<f64>) -> Element {
    let texts = use_texts();
    let typists = use_part(|world, place| {
        let typists = world.typists(place);
        let named = typists.map(|typist| {
            let name = world.person(typist.user_id).map_or_else(
                || typist.username.clone(),
                |user| person(world, place, typist.user_id, user).name,
            );
            (name, typist.until_ms)
        });
        named.collect::<Vec<_>>()
    });
    let typists = typists.unwrap_or_default();
    let now = use_seconds(!typists.is_empty());
    let mut names = typists.into_iter().filter(|(_, until)| *until > now);
    let names: Vec<String> = names.by_ref().map(|(name, _)| name).collect();
    let is_shown = !names.is_empty();
    use_effect(use_reactive!(|is_shown| {
        let mut room = room;
        if !is_shown && *room.peek() > 0.0 {
            room.set(0.0);
        }
    }));
    if !is_shown {
        return rsx! {};
    }
    let dot = |delay: u16| format!("animation-delay:{delay}ms;animation-duration:0.8s");
    rsx! {
        div {
            class: "absolute bottom-full left-4 right-4 px-3 flex items-center text-[12px] text-txt-secondary font-medium select-none pointer-events-none animate-typing-in motion-reduce:animate-none",
            style: "margin-bottom:{GAP}px",
            onresize: move |event| {
                let mut room = room;
                if let Ok(size) = event.get_border_box_size() {
                    let needed = (size.height + GAP).ceil();
                    if (*room.peek() - needed).abs() >= 1.0 {
                        room.set(needed);
                    }
                }
            },
            div { class: "flex items-center gap-2 min-w-0",
                div { class: "flex shrink-0 gap-[2px] bg-surface-elevated/20 rounded-full px-2 py-1",
                    for delay in [0, 150, 300] {
                        div {
                            key: "{delay}",
                            class: "w-[5px] h-[5px] bg-txt-message rounded-full animate-bounce",
                            style: dot(delay),
                        }
                    }
                }
                span { class: "flex min-w-0 max-w-[400px] font-bold whitespace-nowrap",
                    if names.len() > NAMED {
                        span { class: "truncate", {texts.get("chat:composer.typing.several")} }
                    } else {
                        for (index , part) in sentence(names, |slots| {
                            let count = slots.len() as u64;
                            texts.count_with("chat:composer.typing.named", count, &[("names", &texts.list(slots))])
                        }).into_iter().enumerate() {
                            match part {
                                Part::Word(word) => rsx! {
                                    span { key: "{index}", class: "shrink-0 whitespace-pre", {word} }
                                },
                                Part::Name(name) => rsx! {
                                    span { key: "{index}", class: "min-w-0 truncate", {name} }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Part {
    Word(String),
    Name(String),
}

/// The names in the sentence that `write` makes of what stands for them.
fn sentence(names: Vec<String>, write: impl FnOnce(&[String]) -> String) -> Vec<Part> {
    let slots = vec![SLOT.to_string(); names.len()];
    let sentence = write(&slots);
    let mut names = names.into_iter();
    let mut parts = Vec::new();
    for (index, word) in sentence.split(SLOT).enumerate() {
        if index > 0 {
            parts.extend(names.next().map(Part::Name));
        }
        if !word.is_empty() {
            parts.push(Part::Word(word.to_owned()));
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_apart_from_the_words() {
        let names = vec!["Ana".to_owned(), "Bo".to_owned()];
        let parts = sentence(names, |slots| format!("{} write", slots.join(" and ")));
        assert_eq!(
            parts,
            [
                Part::Name("Ana".into()),
                Part::Word(" and ".into()),
                Part::Name("Bo".into()),
                Part::Word(" write".into()),
            ]
        );
    }
}
