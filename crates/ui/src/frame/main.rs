use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::ChannelKind;

use super::{
    direct::{CallButtons, CallStatus, Calling},
    friends::FriendsPage,
    header::{NotificationsButton, Topic},
    rail::Pictures,
    right::RightToggle,
};
use crate::{
    account::use_view,
    calls::{CallStage, use_call, use_phone},
    parts::{BotBadge, Face, HeaderButton, Icon, shapes},
    place::{Place, use_place},
    talk::{Conversation as Talk, TalkHeader},
    texts::{Texts, use_texts},
    transfers::TransfersButton,
    windows::{GroupTab, Window, use_windows},
    wording::{conversation_name, others, write_to},
};

/// The receiver of a telephone.
pub(crate) const PHONE: &str = "M6.62 10.79c1.44 2.83 3.76 5.14 6.59 6.59l2.2-2.2c.27-.27.67-.36 1.02-.24 1.12.37 2.33.57 3.57.57.55 0 1 .45 1 1V20c0 .55-.45 1-1 1-9.39 0-17-7.61-17-17 0-.55.45-1 1-1h3.5c.55 0 1 .45 1 1 0 1.25.2 2.45.57 3.57.11.35.03.74-.25 1.02l-2.2 2.2z";

/// What is open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Open {
    Text {
        id: ConversationId,
        space: SpaceId,
        name: String,
        topic: Option<String>,
    },
    Voice {
        id: ConversationId,
        name: String,
    },
    Conversation {
        id: ConversationId,
        name: String,
        /// What is written to them, as the empty field calls it.
        target: String,
        faces: Vec<Face>,
        icon: Option<String>,
        is_group: bool,
        is_bot: bool,
        /// There is nobody any more who could be called.
        is_deserted: bool,
        members: usize,
    },
}

impl Open {
    /// What is at a place, if it is known.
    pub(crate) fn of(world: &World, id: ConversationId, texts: Texts) -> Option<Self> {
        if let Some((_, channel)) = world.channel(id) {
            let name = channel.name.clone();
            return Some(match channel.kind {
                ChannelKind::Text => Self::Text {
                    id,
                    space: channel.space_id,
                    name,
                    topic: channel.topic.clone().filter(|topic| !topic.is_empty()),
                },
                ChannelKind::Voice => Self::Voice { id, name },
            });
        }
        let conversation = world.conversation(id)?;
        let others = others(world, conversation);
        let is_group = conversation.owner_id.is_some();
        let partner = others.first().and_then(|id| world.person(*id));
        Some(Self::Conversation {
            id,
            name: conversation_name(world, conversation, texts),
            target: write_to(world, conversation, texts),
            icon: conversation.icon.clone(),
            is_group,
            is_bot: !is_group && partner.is_some_and(|partner| partner.is_bot),
            is_deserted: !is_group && partner.is_some_and(|partner| partner.is_deleted),
            members: conversation.members.len(),
            faces: Face::of(world, others),
        })
    }
}

/// The channel or conversation that is open.
#[component]
pub(super) fn Main() -> Element {
    let texts = use_texts();
    let place = use_place();
    let open = use_view(move |world| Open::of(world, place().conversation()?, texts));
    let call = use_call(|session| session.room().map(|room| room.id));
    match open.flatten() {
        None if place() == Place::Home(None) => rsx! {
            FriendsPage {}
        },
        None => rsx! {
            Empty {}
        },
        Some(Open::Voice { id, name }) if call == Some(id) => rsx! {
            CallStage {
                id,
                shape: shapes::VOICE,
                count: "spaces:main.voice.participants",
                placeholder: texts.fill("chat:composer.placeholder.channel", &[("name", &name)]),
                name,
            }
        },
        Some(Open::Voice { id, name }) => rsx! {
            EmptyCall { id, name }
        },
        Some(Open::Conversation {
            id, name, target, ..
        }) if call == Some(id) => rsx! {
            CallStage {
                id,
                shape: PHONE,
                name,
                count: "spaces:main.voice.inCall",
                placeholder: texts.fill("spaces:main.dm.composerPlaceholder", &[("target", &target)]),
            }
        },
        Some(Open::Text {
            id,
            space,
            name,
            topic,
        }) => rsx! {
            Column {
                id,
                tools: rsx! {
                    NotificationsButton { space, channel: id, name: name.clone() }
                },
                placeholder: texts.fill("chat:composer.placeholder.channel", &[("name", &name)]),
                span { class: "text-[20px] font-medium text-txt-tertiary flex-shrink-0 leading-none", "#" }
                span { class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate leading-tight flex-shrink-0 max-w-full",
                    {name.clone()}
                }
                if let Some(topic) = topic {
                    Topic { channel: name, topic }
                }
            }
        },
        Some(Open::Conversation {
            id,
            name,
            target,
            faces,
            icon,
            is_group,
            is_bot,
            is_deserted,
            members,
        }) => rsx! {
            Column {
                id,
                above: rsx! {
                    Calling { id, name: name.clone() }
                },
                below: rsx! {
                    CallStatus { id }
                },
                tools: rsx! {
                    if !is_deserted {
                        CallButtons { id }
                    }
                    AddFriends { id }
                },
                placeholder: texts.fill("spaces:main.dm.composerPlaceholder", &[("target", &target)]),
                if is_group {
                    GroupTitle {
                        id,
                        name,
                        faces,
                        icon,
                        members,
                    }
                } else {
                    Icon { shape: shapes::PERSON, class: "text-txt-tertiary flex-shrink-0" }
                    div { class: "flex items-center gap-1.5 min-w-0",
                        span { class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate", {name} }
                        if is_bot {
                            BotBadge {}
                        }
                    }
                }
            }
        },
    }
}

/// What a group is called and who is in it. All of it opens its settings.
#[component]
fn GroupTitle(
    id: ConversationId,
    name: String,
    faces: Vec<Face>,
    #[props(!optional)] icon: Option<String>,
    members: usize,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let open = move |tab| windows.open(Window::GroupSettings(id, tab));
    rsx! {
        div {
            class: "flex-shrink-0 cursor-pointer",
            "aria-label": texts.get("spaces:main.dm.openGroupSettings"),
            onclick: move |_| open(GroupTab::Overview),
            Pictures { faces, is_group: true, icon, size: 32 }
        }
        span {
            class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate cursor-pointer",
            onclick: move |_| open(GroupTab::Overview),
            {name}
        }
        span {
            class: "text-xs text-txt-tertiary flex-shrink-0 cursor-pointer",
            onclick: move |_| open(GroupTab::Members),
            {texts.count("spaces:main.dm.memberCount", members as u64)}
        }
        button {
            r#type: "button",
            title: texts.get("spaces:main.dm.groupSettings"),
            class: "w-7 h-7 flex items-center justify-center text-txt-tertiary hover:text-txt-primary transition-colors rounded-[6px] hover:bg-interactive-hover flex-shrink-0 touch-hit",
            onclick: move |_| open(GroupTab::Overview),
            Icon { shape: shapes::GEAR, size: 18 }
        }
    }
}

/// Makes a group larger, or one out of a conversation.
#[component]
fn AddFriends(id: ConversationId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    rsx! {
        HeaderButton {
            shape: shapes::ADD_TO_GROUP,
            name: texts.get("spaces:main.dm.addFriends"),
            onclick: move |()| windows.open(Window::AddToConversation(id)),
        }
    }
}

/// The header, which says what is open, and the conversation below it.
#[component]
fn Column(
    id: ConversationId,
    placeholder: String,
    /// The first buttons at the right of the header.
    #[props(default = VNode::empty())]
    tools: Element,
    /// What comes before the header, and what comes after it.
    #[props(default = VNode::empty())]
    above: Element,
    #[props(default = VNode::empty())] below: Element,
    children: Element,
) -> Element {
    rsx! {
        div { class: "flex-1 flex flex-col bg-surface-chat min-w-0 relative",
            // A key counts only in a list: another conversation is another one from scratch.
            for id in [id] {
                Talk {
                    key: "{id}",
                    place: id,
                    placeholder: placeholder.clone(),
                    {above.clone()}
                    TalkHeader { title: children.clone(), tools: tools.clone() }
                    {below.clone()}
                }
            }
        }
    }
}

#[component]
fn Empty() -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex-1 flex flex-col bg-surface-chat relative",
            div { class: "h-12 px-5 flex items-center justify-between border-b border-border-hard",
                span { class: "text-txt-tertiary", {texts.get("spaces:main.selectChannel")} }
                HeaderEnd {}
            }
            div { class: "flex-1 flex items-center justify-center text-txt-tertiary",
                p { {texts.get("spaces:main.selectChannelHint")} }
            }
        }
    }
}

/// What the header of everything ends with.
#[component]
fn HeaderEnd() -> Element {
    rsx! {
        div { class: "flex items-center gap-1 flex-shrink-0",
            TransfersButton {}
            RightToggle {}
        }
    }
}

/// A voice channel one is not in.
#[component]
pub(crate) fn EmptyCall(id: ConversationId, name: String) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    rsx! {
        div { class: "flex-1 flex flex-col bg-surface-base",
            div { class: "h-12 px-5 flex items-center justify-between border-b border-border-hard flex-shrink-0 bg-surface-base",
                div { class: "flex items-center gap-[10px]",
                    Icon { shape: shapes::VOICE, class: "text-txt-tertiary" }
                    span { class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary", {name.clone()} }
                }
                HeaderEnd {}
            }
            div { class: "flex-1 flex flex-col items-center justify-center gap-8 relative",
                div { class: "absolute inset-0 bg-[radial-gradient(ellipse_at_center,rgb(var(--accent-primary)/0.12)_0%,transparent_70%)] animate-gradient-pulse pointer-events-none" }
                div { class: "text-center relative z-10",
                    h2 { class: "text-[28px] font-bold text-txt-primary mb-3", {name} }
                    p { class: "text-txt-tertiary text-[15px]", {texts.get("spaces:main.voice.empty")} }
                }
                button {
                    r#type: "button",
                    class: "relative z-10 px-8 py-3 bg-accent-primary hover:bg-accent-primary-hover text-white font-semibold rounded-full transition-all text-[15px] shadow-[0_4px_20px_rgb(var(--accent-primary)/0.3)]",
                    onclick: move |_| phone.join(id),
                    {texts.get("spaces:main.voice.join")}
                }
            }
        }
    }
}
