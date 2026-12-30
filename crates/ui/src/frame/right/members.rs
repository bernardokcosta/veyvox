//! The members of a space who can see the channel that is open.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::world::{World, people::Heading};
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::{Activity, Status};

use super::{Column, HEADING};
use crate::{
    account::use_view,
    app::use_is_light,
    layers::{Handle, Side, use_menu},
    layout::use_layout,
    parts::{Avatar, BotBadge, readable},
    people::{
        ActivityLine, Crown, Question, accent, is_rich, member_items, member_name, primary,
        use_people,
    },
    talk::color,
    texts::use_texts,
    viewers::{Viewers, use_viewers},
};

const PENCIL: &str = "m16 3 5 5M4 15 16 3l5 5L9 20l-6 1 1-6Z";
/// An answer that takes no longer is not announced.
const LOADING_AFTER: Duration = Duration::from_millis(200);

/// Members with something in common.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    title: Title,
    members: Vec<UserId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Title {
    /// What the owner is called, if they have a title.
    Owner(Option<String>),
    Role(String),
    Online,
    Offline,
}

fn parts(world: &World, id: SpaceId, viewers: &Viewers) -> Option<Vec<Part>> {
    let shown = match viewers {
        Viewers::Unknown => return None,
        Viewers::Everybody => None,
        Viewers::Only(shown) => Some(shown),
    };
    let space = world.space(id)?;
    let roster = world.roster(space, shown);
    let mut parts: Vec<_> = roster
        .groups
        .into_iter()
        .map(|(heading, members)| Part {
            title: match heading {
                Heading::Owner => Title::Owner(space.space.owner_title.clone()),
                Heading::Role(role) => Title::Role(role.name.clone()),
                Heading::Online => Title::Online,
            },
            members,
        })
        .collect();
    if !roster.offline.is_empty() {
        parts.push(Part {
            title: Title::Offline,
            members: roster.offline,
        });
    }
    Some(parts)
}

/// How many there are, once that is known.
pub(crate) fn use_count(id: SpaceId) -> Option<usize> {
    let sight = use_viewers();
    let parts = use_view(move |world| parts(world, id, sight.read().within(id)));
    let parts = parts.flatten()?;
    Some(parts.iter().map(|part| part.members.len()).sum())
}

#[component]
pub(super) fn Members(id: SpaceId) -> Element {
    let texts = use_texts();
    rsx! {
        Column {
            name: texts.get("spaces:members.resizeHandle"),
            background: "bg-surface-members",
            MemberList { id }
        }
    }
}

/// The members, under what they have in common.
#[component]
pub(crate) fn MemberList(id: SpaceId) -> Element {
    let sight = use_viewers();
    let shown = use_view(move |world| parts(world, id, sight.read().within(id)));
    let Some(parts) = shown.flatten() else {
        return rsx! {
            Ghosts {}
        };
    };
    rsx! {
        div { class: "p-3",
            for Part { title, members } in parts {
                div { class: if title == Title::Offline { "" } else { "mb-4" },
                    PartTitle { space: id, title: title.clone(), count: members.len() }
                    for user in members {
                        Member { key: "{user}", space: id, user }
                    }
                }
            }
        }
    }
}

#[component]
fn PartTitle(space: SpaceId, title: Title, count: usize) -> Element {
    let texts = use_texts();
    let people = use_people();
    let is_mine = use_view(move |world| {
        let space = world.space(space);
        space.is_some_and(|space| space.space.owner_id == world.me().id)
    });
    let count = texts.number(count as u64);
    let own = match title {
        Title::Role(name) => name,
        Title::Online => texts.get("common:states.online"),
        Title::Offline => texts.get("common:states.offline"),
        Title::Owner(title) => {
            // One that somebody chose is written as they wrote it.
            let class = if title.is_none() { "uppercase" } else { "" };
            let title = title.unwrap_or_else(|| texts.get("spaces:members.groups.owner"));
            return rsx! {
                div { class: "flex items-center gap-1 px-2 mb-1",
                    h3 {
                        title: "{title}",
                        class: "min-w-0 truncate text-[10.5px] font-bold text-txt-tertiary tracking-[0.06em] {class}",
                        "{title} — {count}"
                    }
                    if is_mine == Some(true) {
                        button {
                            r#type: "button",
                            title: texts.get("spaces:members.ownerTitle.edit"),
                            "aria-label": texts.get("spaces:members.ownerTitle.edit"),
                            class: "shrink-0 rounded text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover -my-1 p-1 touch:-my-4 touch:p-0 touch:h-11 touch:w-11 touch:flex touch:items-center touch:justify-center",
                            onclick: move |_| people.ask(Question::OwnerTitle(space)),
                            svg {
                                width: "12",
                                height: "12",
                                view_box: "0 0 24 24",
                                fill: "none",
                                stroke: "currentColor",
                                stroke_width: "2",
                                path { d: PENCIL }
                            }
                        }
                    }
                }
            };
        }
    };
    rsx! {
        h3 { class: HEADING, "{own} — {count}" }
    }
}

/// What a space calls its owner, if it has a name for that.
#[derive(Debug, Clone, PartialEq)]
struct OwnerTitle(Option<String>);

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    color: Option<String>,
    picture: Option<String>,
    picture_color: Option<String>,
    status: Status,
    is_bot: bool,
    activities: Vec<Activity>,
    custom_status: Option<String>,
    /// What the owner is called, for whoever has a crown.
    crown: Option<OwnerTitle>,
}

impl Shown {
    fn of(world: &World, space_id: SpaceId, id: UserId) -> Option<Self> {
        let space = world.space(space_id)?;
        let user = world.person(id)?;
        let has_crown = space.space.owner_id == id && space.space.owner_display.crown;
        Some(Self {
            name: member_name(world, space_id, id)?,
            color: color(space, id),
            picture: user.avatar.clone(),
            picture_color: user.avatar_color.clone(),
            status: user.status,
            is_bot: user.is_bot,
            activities: world.activities(id).to_vec(),
            custom_status: user.custom_status.clone(),
            crown: has_crown.then(|| OwnerTitle(space.space.owner_title.clone())),
        })
    }
}

#[component]
fn Member(space: SpaceId, user: UserId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let menu = use_menu();
    let is_light = use_is_light()();
    let mut element = use_signal(|| None::<Handle>);
    let shown = use_view(move |world| Shown::of(world, space, user));
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_offline = shown.status == Status::Offline;
    let is_large = !is_offline && is_rich(&shown.activities);
    let edge = primary(&shown.activities).map_or("", |activity| accent(activity.kind));
    let row = super::row(use_layout().is_pocket(), is_large);
    let name_class = match (&shown.color, is_offline) {
        (Some(_), true) => "opacity-faint",
        (Some(_), false) => "",
        (None, true) => "text-txt-tertiary",
        (None, false) => "text-txt-primary",
    };
    let color = shown.color.as_deref();
    let style = color.map(|color| format!("color:{}", readable(color, is_light)));
    let show = move || {
        people.show_next_to(user, Some(space), element.peek().clone(), Side::Left);
    };
    rsx! {
        div {
            role: "button",
            tabindex: "0",
            class: "flex items-center gap-2.5 cursor-pointer transition-all duration-200 ease-out outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent-primary/60",
            class: "{row.class}",
            class: if is_large { "{edge}" },
            onmounted: move |event| element.set(Some(Handle(event.data()))),
            onclick: move |_| show(),
            onkeydown: move |event| {
                let is_space = matches!(event.key(), Key::Character(key) if key == " ");
                if event.key() == Key::Named(NamedKey::Enter) || is_space {
                    event.prevent_default();
                    show();
                }
            },
            oncontextmenu: move |event| {
                menu.open(&event, member_items(&people, space, user, show));
            },
            div { class: if is_offline { "opacity-60" },
                Avatar {
                    picture: shown.picture,
                    name: shown.name.clone(),
                    id: user.to_string(),
                    color: shown.picture_color,
                    size: row.picture,
                    status: Some(shown.status),
                }
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-center gap-1 min-w-0",
                    span {
                        class: "min-w-0 text-[13.5px] leading-[1.2] font-medium truncate {name_class}",
                        style,
                        {shown.name}
                        if shown.is_bot {
                            BotBadge { class: "ml-1.5" }
                        }
                    }
                    if let Some(OwnerTitle(title)) = shown.crown {
                        Crown {
                            name: title.unwrap_or_else(|| texts.get("spaces:members.groups.owner")),
                            is_faint: is_offline,
                        }
                    }
                }
                if !is_offline {
                    ActivityLine { activities: shown.activities, status: shown.custom_status }
                }
            }
        }
    }
}

/// While nobody knows yet who is here.
#[component]
fn Ghosts() -> Element {
    let texts = use_texts();
    let mut is_shown = use_signal(|| false);
    use_future(move || async move {
        sleep(LOADING_AFTER).await;
        is_shown.set(true);
    });
    if !is_shown() {
        return rsx! {};
    }
    let row = |index: u32, width: u32| {
        let delay = format!("animation-delay:{}ms", index * 120);
        rsx! {
            div { key: "{index}", class: "flex items-center gap-3 py-1.5 mb-1",
                div { class: "skeleton skeleton-circle w-8 h-8 flex-shrink-0", style: "{delay}" }
                div { class: "skeleton skeleton-bar", style: "width:{width}%;{delay}" }
            }
        }
    };
    rsx! {
        div {
            class: "px-3 pt-4",
            role: "status",
            "aria-label": texts.get("spaces:members.loading"),
            div { class: "skeleton skeleton-bar h-2 w-[40%] mb-3" }
            for index in 0..2 {
                {row(index, 45 + index * 19 % 30)}
            }
            div { class: "skeleton skeleton-bar h-2 w-[50%] mb-3 mt-5" }
            for index in 0..5 {
                {row(index + 2, 40 + index * 15 % 35)}
            }
        }
    }
}
