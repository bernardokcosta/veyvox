//! Whom an `@` can mean while somebody writes.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    mentions::RoleMention,
};

use super::people::{Named, owner_color, person, space_of};
use crate::{
    app::use_is_light,
    parts::{Avatar, Face, readable, tint},
    texts::{Texts, use_texts},
};

const MOST_PEOPLE: usize = 8;
const MOST_ROLES: usize = 5;
const PICTURE: u16 = 24;
/// The same on a phone.
const LARGE_PICTURE: u16 = 28;

/// Somebody, or a role, that can be mentioned.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Candidate {
    Person {
        named: Named,
        face: Face,
        /// If it says more than the name.
        username: Option<String>,
    },
    Role {
        role: RoleMention,
        name: String,
        color: String,
    },
}

/// What is written into a message to mention somebody.
pub(super) fn mention_of(user: UserId) -> String {
    format!("<@{user}> ")
}

impl Candidate {
    /// What is written into the message.
    pub(super) fn token(&self) -> String {
        match self {
            Self::Person { face, .. } => mention_of(face.id),
            Self::Role { role, .. } => match role {
                RoleMention::Owner => "<@&owner> ".to_owned(),
                RoleMention::Role(id) => format!("<@&{id}> "),
            },
        }
    }

    const fn is_role(&self) -> bool {
        matches!(self, Self::Role { .. })
    }
}

/// Everybody whose name has `typed` in it, and then the roles.
pub(super) fn candidates(
    world: &World,
    place: ConversationId,
    typed: &str,
    viewers: Option<&BTreeSet<UserId>>,
    can_mention_all: bool,
    texts: Texts,
) -> Vec<Candidate> {
    let typed = typed.to_lowercase();
    let matches = |name: &str| name.to_lowercase().contains(&typed);
    let mut found = people(world, place, &typed, viewers);
    let Some(space) = space_of(world, place) else {
        return found;
    };

    let display = &space.space.owner_display;
    let owner = Candidate::Role {
        role: RoleMention::Owner,
        name: space
            .space
            .owner_title
            .clone()
            .unwrap_or_else(|| texts.get("spaces:members.groups.owner")),
        color: owner_color(space),
    };
    let mut roles: Vec<_> = space
        .roles
        .values()
        .filter(|role| !role.is_everyone)
        .collect();
    roles.sort_by_key(|role| std::cmp::Reverse(role.position));
    let roles = roles
        .into_iter()
        .filter(|role| role.mentionable || can_mention_all)
        .map(|role| Candidate::Role {
            role: RoleMention::Role(role.id),
            name: role.name.clone(),
            color: role.color.clone(),
        });
    let owner = (display.mentionable || can_mention_all).then_some(owner);
    let groups = owner.into_iter().chain(roles);
    let groups =
        groups.filter(|it| matches!(it, Candidate::Role { name, .. } if matches(name.as_str())));
    found.extend(groups.take(MOST_ROLES));
    found
}

/// Everybody whose name has `typed` in it, which is in small letters. In a channel only
/// `viewers`, if it is known who they are.
pub(super) fn people(
    world: &World,
    place: ConversationId,
    typed: &str,
    viewers: Option<&BTreeSet<UserId>>,
) -> Vec<Candidate> {
    let matches = |name: &str| name.to_lowercase().contains(typed);
    here(world, place, viewers)
        .into_iter()
        .filter_map(|id| {
            let user = world.person(id)?;
            let named = person(world, place, id, user);
            let is_one =
                matches(&named.name) || matches(user.shown_name()) || matches(&user.username);
            let face = Face::of(world, [id]).pop().filter(|_| is_one)?;
            let username = (user.username != named.name).then(|| user.username.clone());
            Some(Candidate::Person {
                named,
                face,
                username,
            })
        })
        .take(MOST_PEOPLE)
        .collect()
}

/// Everybody who can be mentioned here.
fn here(world: &World, place: ConversationId, viewers: Option<&BTreeSet<UserId>>) -> Vec<UserId> {
    if let Some(space) = space_of(world, place) {
        let members = space.members.keys().copied();
        let members = members.filter(|id| viewers.is_none_or(|viewers| viewers.contains(id)));
        return members.collect();
    }
    let me = world.me().id;
    let conversation = world.conversation(place);
    conversation.map_or_default(|it| {
        let members = it.members.iter().copied();
        members.filter(|id| *id != me).collect()
    })
}

/// A row of a list over the field.
pub(super) const ROW: &str = "flex items-center mx-1 rounded cursor-pointer transition-colors";

/// How much room such a row has: a finger needs more.
pub(super) const fn room(is_pocket: bool) -> &'static str {
    if is_pocket {
        "gap-3 px-3 py-2.5 min-h-[44px]"
    } else {
        "gap-2.5 px-2 py-1.5"
    }
}

/// What such a list is in.
pub(super) const fn shell(is_pocket: bool) -> &'static str {
    if is_pocket {
        "glass-modal rounded-2xl overflow-hidden max-h-[calc(40*var(--app-vh))] overflow-y-auto scrollbar-thin"
    } else {
        "glass rounded-lg overflow-hidden max-h-[320px] overflow-y-auto scrollbar-thin"
    }
}

/// The list of them, above the `@`.
#[component]
pub(super) fn Candidates(
    candidates: Vec<Candidate>,
    selected: usize,
    is_pocket: bool,
    onpick: Callback<Candidate>,
) -> Element {
    let texts = use_texts();
    let heading = "px-2 py-1.5 text-[11px] font-bold text-txt-tertiary uppercase tracking-wider";
    let first_role = candidates.iter().position(Candidate::is_role);
    rsx! {
        div { class: shell(is_pocket),
            for (index , candidate) in candidates.into_iter().enumerate() {
                Fragment { key: "{candidate.token()}",
                    if first_role == Some(index) {
                        div { class: heading, {texts.get("chat:composer.mentionRoles")} }
                    } else if index == 0 {
                        div { class: heading, {texts.get("common:labels.members")} }
                    }
                    Choice { candidate, is_selected: index == selected, is_pocket, onpick }
                }
            }
        }
    }
}

#[component]
fn Choice(
    candidate: Candidate,
    is_selected: bool,
    is_pocket: bool,
    onpick: Callback<Candidate>,
) -> Element {
    let picture = if is_pocket { LARGE_PICTURE } else { PICTURE };
    let size = if is_pocket {
        "text-[15px]"
    } else {
        "text-[14px]"
    };
    let is_light = use_is_light()();
    let picked = candidate.clone();
    rsx! {
        div {
            class: "{ROW} {room(is_pocket)}",
            class: if is_selected { "bg-interactive-selected" } else { "hover:bg-interactive-hover" },
            // Not a click: that comes after the field lost the caret.
            onmousedown: move |event| {
                event.prevent_default();
                onpick.call(picked.clone());
            },
            match candidate {
                Candidate::Person { named, face, username } => rsx! {
                    Avatar {
                        picture: face.picture,
                        name: named.name.clone(),
                        id: face.id.to_string(),
                        color: face.color,
                        size: picture,
                    }
                    div { class: "flex items-center min-w-0 flex-1",
                        span {
                            class: "{size} font-medium shrink-0 max-w-full truncate",
                            style: named.color.as_ref().map(|color| format!("color:{}", readable(color, is_light))),
                            {named.name}
                        }
                        if let Some(username) = username {
                            span { class: "flex min-w-0 overflow-hidden",
                                span { class: "text-[12px] text-txt-tertiary min-w-0 truncate pl-2.5",
                                    "@{username}"
                                }
                            }
                        }
                    }
                },
                Candidate::Role { name, color, .. } => rsx! {
                    span {
                        "aria-hidden": "true",
                        class: "text-[13px] shrink-0 rounded-full flex items-center justify-center font-semibold",
                        style: "width:{picture}px;height:{picture}px;color:{readable(&color, is_light)};background-color:{tint(&color)}",
                        "@"
                    }
                    span {
                        class: "{size} font-medium min-w-0 truncate",
                        style: "color:{readable(&color, is_light)}",
                        {name}
                    }
                },
            }
        }
    }
}
