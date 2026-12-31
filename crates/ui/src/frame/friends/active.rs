//! What friends are doing.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Activity, ActivityKind, Status};

use crate::{
    account::use_view,
    frame::right,
    layers::{Handle, Side},
    layout::use_layout,
    parts::Avatar,
    people::{ActivityLine, accent, is_rich, primary, use_people},
};

/// The friends: who does something, who is there, and who is not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Circle {
    pub(super) active: Vec<UserId>,
    pub(super) online: Vec<UserId>,
    pub(super) offline: Vec<UserId>,
}

impl Circle {
    pub(super) fn of(world: &World) -> Self {
        let mut circle = Self::default();
        for (friend, _) in world.friends() {
            let does_something = primary(world.activities(friend.id))
                .is_some_and(|activity| activity.kind != ActivityKind::Custom);
            let part = if friend.status == Status::Offline {
                &mut circle.offline
            } else if does_something {
                &mut circle.active
            } else {
                &mut circle.online
            };
            part.push(friend.id);
        }
        circle
    }

    pub(super) fn is_empty(&self) -> bool {
        self.active.is_empty() && self.online.is_empty() && self.offline.is_empty()
    }
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    picture: Option<String>,
    color: Option<String>,
    status: Status,
    custom_status: Option<String>,
    activities: Vec<Activity>,
}

/// Somebody, and what they are doing.
#[component]
pub(super) fn Friend(id: UserId) -> Element {
    let people = use_people();
    let mut element = use_signal(|| None::<Handle>);
    let shown = use_view(move |world| {
        let user = world.person(id)?;
        Some(Shown {
            name: user.shown_name().to_owned(),
            picture: user.avatar.clone(),
            color: user.avatar_color.clone(),
            status: user.status,
            custom_status: user.custom_status.clone(),
            activities: world.activities(id).to_vec(),
        })
    });
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_offline = shown.status == Status::Offline;
    let is_large = !is_offline && is_rich(&shown.activities);
    let edge = primary(&shown.activities).map_or("", |activity| accent(activity.kind));
    let row = right::row(use_layout().is_pocket(), is_large);
    rsx! {
        div {
            class: "flex items-center gap-2.5 cursor-pointer transition-all duration-200 ease-out touch:min-h-11",
            class: "{row.class}",
            class: if is_large { "{edge}" },
            onmounted: move |event| element.set(Some(Handle(event.data()))),
            onclick: move |_| people.show_next_to(id, None, element.peek().clone(), Side::Left),
            div { class: if is_offline { "opacity-60" },
                Avatar {
                    picture: shown.picture,
                    name: shown.name.clone(),
                    id: id.to_string(),
                    color: shown.color,
                    size: row.picture,
                    status: Some(shown.status),
                }
            }
            div { class: "flex-1 min-w-0",
                span {
                    class: "block text-[13.5px] leading-[1.2] font-medium truncate",
                    class: if is_offline { "text-txt-tertiary" } else { "text-txt-primary" },
                    {shown.name}
                }
                if !is_offline {
                    ActivityLine { activities: shown.activities, status: shown.custom_status }
                }
            }
        }
    }
}
