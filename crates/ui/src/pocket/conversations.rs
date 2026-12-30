//! The direct conversations, and the friends who are there.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::Status;

use super::{Step, shapes, use_pocket};
use crate::{
    account::use_view,
    clock::use_seconds,
    frame::rail::Pictures,
    layers::{action, use_menu},
    parts::{self, Avatar, Drawn, Face, status_class},
    people::{Mascot, Mood, Question, use_people},
    place::{Place, use_place},
    texts::use_texts,
    windows::{Window, use_windows},
    wording::{conversation_name, last_line, others, short_ago},
};

#[component]
pub(super) fn ConversationsScreen() -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let windows = use_windows();
    let ids = use_view(|world| {
        let mut all = world.conversations(None);
        // The newest first, read or not: what is unread has a dot.
        all.sort_by_key(|it| {
            let last = it.last_message.as_ref().map(|message| message.created_at);
            std::cmp::Reverse(last.unwrap_or(it.created_at))
        });
        all.into_iter().map(|it| it.id).collect::<Vec<_>>()
    });
    let ids = ids.unwrap_or_default();
    rsx! {
        div { class: "flex flex-col h-full bg-surface-base relative",
            header { class: "h-12 flex items-center justify-between px-4 border-b border-border-soft flex-shrink-0",
                h1 { class: "text-base font-semibold text-txt-primary", {texts.get("dm:list.title")} }
                button {
                    r#type: "button",
                    class: "h-8 touch:h-10 px-3 rounded-lg text-xs font-medium text-accent-primary hover:bg-interactive-hover transition-colors",
                    onclick: move |_| pocket.open(Step::Friends),
                    {texts.get("common:labels.friends")}
                }
            }
            Friends {}
            div { class: "flex-1 overflow-y-auto pb-20",
                if ids.is_empty() {
                    div { class: "flex flex-col items-center justify-center h-40 opacity-80",
                        Mascot { mood: Mood::Sleeping, class: "w-20 h-20 mb-2" }
                        p { class: "text-txt-tertiary text-sm", {texts.get("dm:list.empty")} }
                    }
                }
                for id in ids {
                    Row { key: "{id}", id }
                }
            }
            button {
                r#type: "button",
                class: "absolute bottom-6 right-4 w-14 h-14 rounded-full bg-accent-primary text-white shadow-elevation-high flex items-center justify-center z-20 hover:bg-accent-primary-hover active:bg-accent-primary-active transition-colors",
                "aria-label": texts.get("spaces:sidebar.dmList.newDm"),
                onclick: move |_| windows.open(Window::NewConversation),
                Drawn { shape: shapes::WRITE }
            }
        }
    }
}

/// The friends who are there, in a row that moves sideways.
fn present(world: &World) -> Vec<(Face, Status)> {
    let friends = world
        .friends()
        .filter(|(friend, _)| friend.status != Status::Offline);
    friends
        .filter_map(|(friend, _)| Some((Face::of(world, [friend.id]).pop()?, friend.status)))
        .collect()
}

#[component]
fn Friends() -> Element {
    let people = use_people();
    let friends = use_view(present).unwrap_or_default();
    if friends.is_empty() {
        return rsx! {};
    }
    let write = move |id: UserId| people.write_to(id, || {});
    rsx! {
        div { class: "px-4 py-3 border-b border-border-soft flex-shrink-0",
            div { class: "flex gap-3 overflow-x-auto no-scrollbar",
                for (face , status) in friends {
                    button {
                        key: "{face.id}",
                        r#type: "button",
                        class: "flex flex-col items-center gap-1 flex-shrink-0 w-14",
                        onclick: move |_| write(face.id),
                        div { class: "relative",
                            Avatar {
                                picture: face.picture.clone(),
                                name: face.name.clone(),
                                id: face.id.to_string(),
                                color: face.color.clone(),
                                size: 40,
                            }
                            span { class: "absolute bottom-0 right-0 w-3 h-3 rounded-full border-2 border-surface-base {status_class(status)}" }
                        }
                        span { class: "text-[10px] text-txt-secondary truncate w-full text-center", {face.name.clone()} }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    faces: Vec<Face>,
    icon: Option<String>,
    is_group: bool,
    is_unread: bool,
    line: Option<String>,
    at_ms: Option<i64>,
}

#[component]
fn Row(id: ConversationId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let menu = use_menu();
    let mut place = use_place();
    let shown = use_view(move |world| {
        let conversation = world.conversation(id)?;
        Some(Shown {
            name: conversation_name(world, conversation, texts),
            faces: Face::of(world, others(world, conversation)),
            icon: conversation.icon.clone(),
            is_group: conversation.owner_id.is_some(),
            is_unread: world.unread().is_unread(id),
            line: last_line(world, conversation, texts),
            at_ms: conversation
                .last_message
                .as_ref()
                .map(|message| message.created_at),
        })
    });
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_unread = shown.is_unread;
    let is_group = shown.is_group;
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-4 py-3 hover:bg-interactive-hover text-left transition-colors",
            onclick: move |_| place.set(Place::Home(Some(id))),
            oncontextmenu: move |event| {
                event.prevent_default();
                if is_group {
                    let leave = action(
                        texts.get("dm:list.leaveGroup"),
                        parts::shapes::LEAVE,
                        move || people.ask(Question::LeaveGroup(id)),
                    );
                    menu.open(&event, vec![leave.danger()]);
                }
            },
            div { class: "relative flex-shrink-0",
                Pictures { faces: shown.faces, is_group, icon: shown.icon, size: 40 }
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-center justify-between gap-2",
                    span {
                        class: "text-sm truncate text-txt-primary",
                        class: if is_unread { "font-semibold" },
                        {shown.name}
                    }
                    if let Some(at_ms) = shown.at_ms {
                        Ago { at_ms }
                    }
                }
                if let Some(line) = shown.line {
                    p {
                        class: "text-xs truncate mt-0.5",
                        class: if is_unread { "text-txt-secondary font-medium" } else { "text-txt-tertiary" },
                        {line}
                    }
                }
            }
            if is_unread {
                span { class: "w-2.5 h-2.5 rounded-full bg-accent-primary flex-shrink-0" }
            }
        }
    }
}

/// How long ago, for as long as it is seen.
#[component]
fn Ago(at_ms: i64) -> Element {
    let texts = use_texts();
    let now = use_seconds(true);
    let text = use_memo(use_reactive!(|(at_ms, now)| short_ago(at_ms, now, texts)));
    rsx! {
        span { class: "text-[11px] text-txt-tertiary flex-shrink-0", {text()} }
    }
}
