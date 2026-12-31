//! What the pages of the friends are made of. Their look is that of the settings.

use dioxus::prelude::*;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Activity, Status};

use crate::{
    account::use_view,
    layers::{Handle, Side},
    parts::{Avatar, BotBadge},
    people::{Mascot, Mood, use_people},
};

/// How large the picture of somebody is in a row.
const PICTURE: u16 = 40;

/// Something that belongs together, in a box under its name if it has one.
#[component]
pub(super) fn Section(#[props(!optional)] title: Option<String>, children: Element) -> Element {
    rsx! {
        section {
            if let Some(title) = title {
                h2 { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5 px-1",
                    {title}
                }
            }
            div { class: "card p-1.5", {children} }
        }
    }
}

/// There is nothing here: a creature says so, and below it is what can be done about it.
#[component]
pub(super) fn Nothing(
    mood: Mood,
    text: String,
    #[props(default = VNode::empty())] children: Element,
) -> Element {
    rsx! {
        div { class: "card flex flex-col items-center px-6 py-10 text-center",
            Mascot { mood, class: "w-28 h-28 mb-3" }
            p { class: "text-sm text-txt-secondary max-w-[320px] mb-4", {text} }
            {children}
        }
    }
}

/// How somebody looks in a row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shown {
    pub(super) name: String,
    pub(super) username: String,
    picture: Option<String>,
    color: Option<String>,
    pub(super) status: Status,
    is_bot: bool,
    pub(super) own_status: Option<String>,
    pub(super) activities: Vec<Activity>,
}

pub(super) fn use_shown(id: UserId) -> Option<Shown> {
    use_view(move |world| {
        let user = world.person(id)?;
        Some(Shown {
            name: user.shown_name().to_owned(),
            username: user.username.clone(),
            picture: user.avatar.clone(),
            color: user.avatar_color.clone(),
            status: user.status,
            is_bot: user.is_bot,
            own_status: user.custom_status.clone().filter(|it| !it.is_empty()),
            activities: world.activities(id).to_vec(),
        })
    })
    .flatten()
}

/// Somebody: their picture, which shows who they are, their name, and `line` below it. What
/// can be done stands at the right.
#[component]
pub(super) fn Person(
    id: UserId,
    shown: Shown,
    /// Whether the name to sign in with stands beside the other one.
    #[props(default)]
    has_username: bool,
    line: Element,
    children: Element,
) -> Element {
    let people = use_people();
    let mut element = use_signal(|| None::<Handle>);
    let name = shown.name;
    rsx! {
        button {
            r#type: "button",
            "aria-label": name,
            class: "flex flex-shrink-0 rounded-full",
            onmounted: move |event| element.set(Some(Handle(event.data()))),
            onclick: move |event| {
                event.stop_propagation();
                people.show_next_to(id, None, element.peek().clone(), Side::Right);
            },
            Avatar {
                picture: shown.picture,
                name: name.clone(),
                id: id.to_string(),
                color: shown.color,
                size: PICTURE,
                status: Some(shown.status),
            }
        }
        div { class: "flex-1 min-w-0",
            div { class: "flex items-center gap-1.5 min-w-0",
                span { class: "text-sm font-semibold text-txt-primary truncate", {name.clone()} }
                if shown.is_bot {
                    BotBadge {}
                }
                if has_username {
                    span { class: "text-xs text-txt-tertiary truncate", "@{shown.username}" }
                }
            }
            {line}
        }
        div { class: "flex items-center gap-1.5 flex-shrink-0", {children} }
    }
}
