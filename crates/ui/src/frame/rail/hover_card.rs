//! Who is in the calls of a space, next to its button.

use std::time::Duration;

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;
use veyvox_domain::ids::SpaceId;

use crate::{
    account::use_view,
    layers::{Align, At, Floating, Handle, Side},
    layout::use_layout,
    parts::{Avatar, Face, Tooltip},
    texts::use_texts,
};

/// As long as for the name of something.
const SHOW_AFTER: Duration = Duration::from_millis(300);
/// Time to get from the button to the card, whose faces have names.
const HIDE_AFTER: Duration = Duration::from_millis(150);
/// The faces that are shown. The others are only counted.
const FACES: usize = 5;

/// The first ones, and how many there are besides.
fn split<T>(mut all: Vec<T>) -> (Vec<T>, usize) {
    let others = all.len().saturating_sub(FACES);
    all.truncate(FACES);
    (all, others)
}

/// Shows who is in a call there while the mouse is over what is inside. Nothing if nobody is.
#[component]
pub(super) fn VoiceCard(
    space: SpaceId,
    name: String,
    #[props(default = "relative inline-flex".to_owned())] class: String,
    children: Element,
) -> Element {
    let mut anchor = use_signal(|| None::<Handle>);
    let mut is_open = use_signal(|| false);
    let mut waiting = use_signal(|| None::<Task>);
    let layout = use_layout();
    let turn = use_callback(move |is_shown: bool| {
        if is_shown && layout.is_touched() {
            return;
        }
        if let Some(task) = waiting.take() {
            task.cancel();
        }
        if *is_open.peek() == is_shown {
            return;
        }
        waiting.set(Some(spawn(async move {
            sleep(if is_shown { SHOW_AFTER } else { HIDE_AFTER }).await;
            is_open.set(is_shown);
        })));
    });
    let people = use_view(move |world| {
        let space = world.space(space)?;
        Some(Face::of(world, world.people_in_calls(space)))
    });
    let people = people.flatten().unwrap_or_default();
    let shown = anchor().filter(|_| is_open() && !people.is_empty());
    rsx! {
        div {
            class,
            onmounted: move |event| anchor.set(Some(Handle(event.data()))),
            onmouseenter: move |_| turn.call(true),
            onmouseleave: move |_| turn.call(false),
            // Whatever the press does, it is about something else than who is there.
            onmousedown: move |_| is_open.set(false),
            {children}
        }
        if let Some(anchor) = shown {
            Floating {
                at: At::Element(anchor),
                side: Side::Right,
                align: Align::Center,
                ondismiss: move |()| is_open.set(false),
                div {
                    role: "tooltip",
                    class: "w-max min-w-[200px] glass rounded-lg overflow-hidden",
                    onmouseenter: move |_| turn.call(true),
                    onmouseleave: move |_| turn.call(false),
                    InCalls { name, people }
                }
            }
        }
    }
}

#[component]
fn InCalls(name: String, people: Vec<Face>) -> Element {
    let texts = use_texts();
    let count = people.len() as u64;
    let (shown, others) = split(people);
    rsx! {
        div { class: "px-3 py-2 border-b border-border-hard",
            p { class: "text-sm font-medium text-txt-primary whitespace-nowrap", {name} }
            p { class: "mt-0.5 text-xs font-bold uppercase tracking-wider text-txt-tertiary",
                {texts.count("spaces:sidebar.space.voiceHeading", count)}
            }
        }
        div { class: "mx-[9px] my-[7px] p-[3px] flex gap-1.5",
            for face in shown {
                Tooltip { key: "{face.id}", text: face.name.clone(),
                    Avatar {
                        picture: face.picture.clone(),
                        name: face.name.clone(),
                        id: "{face.id}",
                        color: face.color,
                        size: 32,
                    }
                }
            }
            if others > 0 {
                span {
                    class: "flex items-center justify-center w-8 h-8 rounded-full bg-tint/[0.08] text-[12px] font-bold tabular-nums text-txt-secondary",
                    "aria-label": texts.count("spaces:sidebar.space.voiceMore", others as u64),
                    "+{others}"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(1, 1, 0)]
    #[case(5, 5, 0)]
    #[case(8, 5, 3)]
    fn the_first_five_are_shown_and_the_others_counted(
        #[case] people: usize,
        #[case] shown: usize,
        #[case] others: usize,
    ) {
        let (faces, rest) = split(vec![(); people]);
        assert_eq!((faces.len(), rest), (shown, others));
    }
}
