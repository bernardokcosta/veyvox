//! Somebody in a group.

use dioxus::prelude::*;
use veyvox_client::world::{World, people::Friendship};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::Status;

use super::{Question, Step, plain, use_people};
use crate::{
    account::use_view,
    layers::{Handle, Item, Side, use_menu},
    parts::{Avatar, Icon},
    text::emoji::with_emojis,
    texts::use_texts,
};

const CROWN: &str = "M5 16l-2-9 5 4 4-7 4 7 5-4-2 9H5zm0 2h14v2H5v-2z";

/// Who is in a group: its owner, and the others by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GroupRoster {
    pub(crate) owner: Option<UserId>,
    pub(crate) online: Vec<UserId>,
    pub(crate) offline: Vec<UserId>,
}

impl GroupRoster {
    /// `None` for what is not a group, or not known.
    pub(crate) fn of(world: &World, id: ConversationId) -> Option<Self> {
        let group = world.conversation(id)?;
        let owner = group.owner_id?;
        let members = group.members.iter().filter(|id| **id != owner);
        let mut others: Vec<_> = members
            .filter_map(|id| world.person(*id))
            .map(|user| (user.shown_name().to_lowercase(), user))
            .collect();
        others.sort_by(|(one, _), (other, _)| one.cmp(other));
        let (offline, online): (Vec<_>, Vec<_>) = others
            .into_iter()
            .partition(|(_, user)| user.status == Status::Offline);
        let ids = |part: Vec<(String, &veyvox_protocol::User)>| {
            part.into_iter().map(|(_, user)| user.id).collect()
        };
        Some(Self {
            owner: group.members.contains(&owner).then_some(owner),
            online: ids(online),
            offline: ids(offline),
        })
    }

    /// Everybody, the owner first and the others by name.
    pub(crate) fn by_name(&self, world: &World) -> Vec<UserId> {
        let name = |id: &UserId| {
            let person = world.person(*id);
            person.map(|person| person.shown_name().to_lowercase())
        };
        let mut others: Vec<UserId> = self.online.iter().chain(&self.offline).copied().collect();
        others.sort_by_key(name);
        self.owner.into_iter().chain(others).collect()
    }

    pub(crate) fn len(&self) -> usize {
        usize::from(self.owner.is_some()) + self.online.len() + self.offline.len()
    }
}

/// What a row shows, and what can be done.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    picture: Option<String>,
    color: Option<String>,
    status: Status,
    custom_status: Option<String>,
    is_owner: bool,
    /// The group is the reader's, and this is somebody else.
    can_decide: bool,
    is_friend: bool,
}

impl Shown {
    fn of(world: &World, group: ConversationId, id: UserId) -> Option<Self> {
        let user = world.person(id)?;
        let owner = world.conversation(group)?.owner_id;
        let me = world.me().id;
        Some(Self {
            name: user.shown_name().to_owned(),
            picture: user.avatar.clone(),
            color: user.avatar_color.clone(),
            status: user.status,
            custom_status: user.custom_status.clone().filter(|it| !it.is_empty()),
            is_owner: owner == Some(id),
            can_decide: owner == Some(me) && id != me,
            is_friend: world.friendship(id) == Friendship::Friends,
        })
    }
}

/// A row for somebody in a group.
#[component]
pub(crate) fn GroupMember(group: ConversationId, user: UserId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let menu = use_menu();
    let mut row = use_signal(|| None::<Handle>);
    let mut face = use_signal(|| None::<Handle>);
    let shown = use_view(move |world| Shown::of(world, group, user));
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_offline = shown.status == Status::Offline;
    let (can_decide, is_friend) = (shown.can_decide, shown.is_friend);
    let items = move || {
        let get = |key: &str| texts.get(key);
        let mut items = vec![plain(get("dm:memberRow.viewProfile"), move || {
            people.show_next_to(user, None, row.peek().clone(), Side::Left);
        })];
        if can_decide {
            let transfer = move || people.ask(Question::TransferGroup(group, user));
            items.push(plain(get("dm:memberRow.transferOwnership"), transfer));
            let remove = move || people.ask(Question::RemoveFromGroup(group, user));
            items.push(plain(get("dm:memberRow.removeFromGroup"), remove).danger());
        }
        if can_decide && is_friend {
            items.push(Item::Line);
        }
        if is_friend {
            let remove = move || {
                let step = Step::Remove(user);
                people.desk.request(move |api| step.take(api));
            };
            items.push(plain(get("dm:memberRow.removeFriend"), remove).danger());
        }
        items
    };
    rsx! {
        div {
            class: "group flex items-center gap-2.5 px-2 py-1.5 rounded-[6px] hover:bg-interactive-hover transition-colors select-none",
            onmounted: move |event| row.set(Some(Handle(event.data()))),
            oncontextmenu: move |event| menu.open(&event, items()),
            div {
                class: "flex-shrink-0 cursor-pointer",
                onmounted: move |event| face.set(Some(Handle(event.data()))),
                onclick: move |_| people.show_next_to(user, None, face.peek().clone(), Side::Left),
                Avatar {
                    picture: shown.picture,
                    name: shown.name.clone(),
                    id: user.to_string(),
                    color: shown.color,
                    size: 32,
                    status: (!is_offline).then_some(shown.status),
                }
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-center gap-1.5 min-w-0",
                    span {
                        class: "text-[13.5px] leading-[1.2] font-medium truncate",
                        class: if is_offline { "text-txt-tertiary" } else { "text-txt-primary" },
                        {shown.name}
                    }
                    if shown.is_owner {
                        span {
                            class: "inline-flex text-accent-amber flex-shrink-0",
                            title: texts.get("dm:memberRow.ownerTooltip"),
                            Icon { shape: CROWN, size: 12 }
                        }
                    }
                }
                if let Some(status) = shown.custom_status.filter(|_| !is_offline) {
                    div { class: "text-[11px] leading-[1.3] text-txt-tertiary truncate",
                        {with_emojis(&status).into_owned()}
                    }
                }
            }
            button {
                r#type: "button",
                "aria-label": texts.get("dm:memberRow.actions"),
                class: "flex-shrink-0 w-6 h-6 flex items-center justify-center rounded-[4px] text-txt-tertiary hover:text-txt-primary hover:bg-interactive-active transition-opacity opacity-0 group-hover:opacity-100 focus:opacity-100 touch-hit touch:opacity-100",
                onclick: move |event| {
                    event.stop_propagation();
                    menu.open(&event, items());
                },
                svg {
                    width: "16",
                    height: "16",
                    view_box: "0 0 24 24",
                    fill: "currentColor",
                    circle { cx: "12", cy: "5", r: "1.6" }
                    circle { cx: "12", cy: "12", r: "1.6" }
                    circle { cx: "12", cy: "19", r: "1.6" }
                }
            }
        }
    }
}
