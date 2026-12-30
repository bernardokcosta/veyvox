use dioxus::prelude::*;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::Status;

use super::{find::FindBar, rail::Pictures, resize::ResizeHandle, under::use_under};
use crate::{
    account::use_view,
    desk::use_desk,
    host::now_ms,
    layers::{Item, action, use_menu},
    parts::{BotBadge, Face, Icon, shapes},
    people::{Mascot, Mood, People, Question, use_people},
    place::{Place, use_place},
    texts::use_texts,
    windows::{Window, use_windows},
    wording::{conversation_name, last_line, last_time, others},
};

const NEW: &str =
    "M8 2a.5.5 0 01.5.5v5h5a.5.5 0 010 1h-5v5a.5.5 0 01-1 0v-5h-5a.5.5 0 010-1h5v-5A.5.5 0 018 2z";
const SIDEBAR: &str = "M5 3h14a3 3 0 013 3v12a3 3 0 01-3 3H5a3 3 0 01-3-3V6a3 3 0 013-3zm0 2a1 1 0 00-1 1v12a1 1 0 001 1h3V5H5zm5 0v14h9a1 1 0 001-1V6a1 1 0 00-1-1h-9z";
/// The server keeps no more in the narrow strip.
const MOST_KEPT: usize = 50;

/// Keeps a conversation in the narrow strip at the left, or no longer.
pub(super) fn keep_item(people: &People, id: ConversationId) -> Item {
    let people = *people;
    let known = people.desk.known.peek();
    let kept = known
        .as_ref()
        .map(|world| world.sidebar().conversations.clone());
    let kept = kept.unwrap_or_default();
    let is_kept = kept.contains(&id);
    let is_full = !is_kept && kept.len() >= MOST_KEPT;
    let name = if is_kept {
        "spaces:sidebar.keptDms.remove"
    } else {
        "spaces:sidebar.keptDms.keep"
    };
    action(people.texts.get(name), SIDEBAR, move || {
        let mut next = kept.clone();
        next.retain(|other| *other != id);
        if !is_kept {
            next.push(id);
        }
        people
            .desk
            .request(move |api| async move { api.keep_conversations(&next).await });
    })
    .off_if(is_full)
}

/// What can be done with a conversation.
fn items(people: &People, id: ConversationId) -> Vec<Item> {
    let mut items = vec![keep_item(people, id)];
    let people = *people;
    let known = people.desk.known.peek();
    let Some((world, conversation)) = known
        .as_ref()
        .and_then(|world| Some((world, world.conversation(id)?)))
    else {
        return items;
    };
    let get = |key: &str| people.texts.get(key);
    if conversation.owner_id.is_some() {
        let leave = action(
            get("spaces:sidebar.dmList.leaveGroup"),
            shapes::LEAVE,
            move || {
                people.ask(Question::LeaveGroup(id));
            },
        );
        items.push(leave.danger());
    } else if let Some(partner) = others(world, conversation).first().copied() {
        let label = get("spaces:inviteFriend.contextMenu");
        items.push(action(label, shapes::ADD_PEOPLE, move || {
            people.windows.open(Window::InviteFriend(partner));
        }));
    }
    items
}

/// The list of direct conversations.
#[component]
pub(super) fn Conversations() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let place = use_place();
    let ids = use_view(move |world| {
        let shown = world.conversations(place().conversation()).into_iter();
        shown.map(|it| it.id).collect::<Vec<_>>()
    });
    let ids = ids.unwrap_or_default();
    let under = use_under();
    rsx! {
        div { class: "flex-1 desktop:w-full relative bg-surface-channel flex flex-col flex-shrink-0 select-none desktop:pl-[72px] border-r border-border-hard",
            ResizeHandle { label: texts.get("dm:list.resizeHandle") }
            div { class: "h-12 px-[10px] flex items-center border-b border-border-hard z-10", FindBar {} }
            div {
                class: "flex-1 overflow-y-auto pt-3 px-2 no-scrollbar",
                style: "padding-bottom:{under}px",
                div { class: "px-2 mb-1 flex items-center justify-between group",
                    span { class: "text-[12px] font-bold text-txt-tertiary tracking-wider",
                        {texts.get("spaces:sidebar.directMessages")}
                    }
                    button {
                        r#type: "button",
                        class: "text-txt-tertiary hover:text-txt-primary transition-colors touch-hit",
                        title: texts.get("spaces:sidebar.dmList.newDm"),
                        onclick: move |_| windows.open(Window::NewConversation),
                        Icon { shape: NEW, size: 16, of: 16 }
                    }
                }
                div { class: "space-y-[2px]",
                    if ids.is_empty() {
                        div { class: "flex flex-col items-center py-6 opacity-80",
                            Mascot { mood: Mood::Sleeping, class: "w-20 h-20 mb-2" }
                            p { class: "text-[13px] text-txt-tertiary",
                                {texts.get("spaces:sidebar.dmList.empty")}
                            }
                        }
                    }
                    for id in ids {
                        ConversationRow { key: "{id}", id }
                    }
                }
            }
        }
    }
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    faces: Vec<Face>,
    is_group: bool,
    icon: Option<String>,
    status: Option<Status>,
    is_bot: bool,
    is_unread: bool,
    line: Option<String>,
    time: Option<String>,
}

#[component]
fn ConversationRow(id: ConversationId) -> Element {
    let texts = use_texts();
    let mut place = use_place();
    let desk = use_desk();
    let people = use_people();
    let menu = use_menu();
    let is_active = place().conversation() == Some(id);
    let shown = use_view(move |world| {
        let conversation = world.conversation(id)?;
        let others = others(world, conversation);
        let is_group = conversation.owner_id.is_some();
        let partner = others
            .first()
            .and_then(|id| world.person(*id))
            .filter(|_| !is_group);
        let last = conversation.last_message.as_ref();
        let members = || format!("{} Members", conversation.members.len());
        let line = if world.calls().room(id).is_some() {
            Some(format!("☎ {}", texts.get("voice:callOngoing")))
        } else {
            last_line(world, conversation, texts).or_else(|| is_group.then(members))
        };
        Some(Shown {
            name: conversation_name(world, conversation, texts),
            faces: Face::of(world, others.iter().copied()),
            is_group,
            icon: conversation.icon.clone(),
            status: partner.map(|partner| partner.status),
            is_bot: partner.is_some_and(|partner| partner.is_bot),
            is_unread: world.unread().is_unread(id),
            line,
            time: last.map(|message| last_time(message.created_at, now_ms(), texts)),
        })
    });
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_unread = shown.is_unread && !is_active;

    let row = if is_active {
        "bg-interactive-selected text-txt-primary"
    } else if is_unread {
        "text-txt-primary hover:bg-interactive-hover"
    } else {
        "text-txt-tertiary hover:bg-interactive-hover hover:text-txt-secondary"
    };
    let name = if is_active {
        "text-txt-primary font-medium"
    } else if is_unread {
        "text-txt-primary font-semibold"
    } else {
        "text-txt-tertiary group-hover:text-txt-secondary font-medium"
    };
    let details = if is_active || is_unread {
        "text-txt-secondary"
    } else {
        "text-txt-tertiary group-hover:text-txt-secondary"
    };
    let close = if is_active {
        "opacity-100"
    } else {
        "opacity-0 group-hover:opacity-100 touch:opacity-100"
    };
    let is_group = shown.is_group;
    rsx! {
        div {
            class: "relative flex items-center gap-3 px-2 h-[44px] rounded-[6px] cursor-pointer transition-colors group {row}",
            onclick: move |_| place.set(Place::Home(Some(id))),
            oncontextmenu: move |event| menu.open(&event, items(&people, id)),
            if is_active {
                ActiveMark {}
            }
            if is_unread {
                div { class: "absolute -left-1 w-1 h-2 bg-txt-primary rounded-r-full" }
            }
            Pictures {
                faces: shown.faces,
                is_group,
                icon: shown.icon,
                size: 32,
                status: shown.status,
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-center gap-1 min-w-0",
                    div { class: "flex items-center gap-1.5 min-w-0",
                        span { class: "text-[15px] truncate leading-tight {name}", {shown.name} }
                        if shown.is_bot {
                            BotBadge {}
                        }
                    }
                    if let Some(time) = shown.time {
                        span { class: "text-[11px] ml-auto flex-shrink-0 {details}", {time} }
                    }
                }
                if let Some(line) = shown.line {
                    div { class: "text-[12px] truncate leading-tight mt-0.5 {details}", {line} }
                }
            }
            button {
                class: "{close} text-txt-tertiary hover:text-txt-primary transition-opacity flex-shrink-0 ml-1",
                title: texts.get(if is_group { "dm:list.leaveGroup" } else { "dm:list.close" }),
                onclick: move |event| {
                    event.stop_propagation();
                    if is_group {
                        people.ask(Question::LeaveGroup(id));
                        return;
                    }
                    if is_active {
                        place.set(Place::Home(None));
                    }
                    // The server tells every device of the account, this one too.
                    desk.request(move |api| async move { api.close_conversation(id).await });
                },
                Icon { shape: shapes::CLOSE, size: 16 }
            }
        }
    }
}

/// At the left of the row that is open.
#[component]
pub(super) fn ActiveMark() -> Element {
    rsx! {
        div {
            class: "absolute -left-[2px] top-1/2 -translate-y-1/2 w-[3px] bg-txt-primary rounded-r-full",
            style: "height:55%;opacity:0.7",
        }
    }
}
