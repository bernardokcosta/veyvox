//! The parts that the small profile and the large one have in common.

use dioxus::prelude::*;
use veyvox_client::world::people::Friendship;
use veyvox_domain::ids::{RoleId, SpaceId, UserId};
use veyvox_protocol::{Activity, Mutuals, User};

use super::Crown;
use crate::{
    account::{use_api, use_view},
    app::use_is_light,
    desk::use_desk,
    parts::{person_gradient, picture_address, readable},
    talk::{Link, owner_color},
    text::{
        emoji::with_emojis,
        markdown::{Block, Inline, read},
    },
    texts::use_texts,
};

/// How much darker the second colour of a banner is that has only one.
const DARKER: u8 = 40;
/// How strong the colours of a banner are.
const STRENGTH: &str = "99";
const NO_COLOR: &str = "#b9bbbe";

/// The owner of the space, as their profile says it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Owner {
    title: Option<String>,
    color: String,
}

/// A role somebody has.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Held {
    id: RoleId,
    name: String,
    color: String,
}

/// What a profile shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Facts {
    pub(crate) user: User,
    pub(crate) activities: Vec<Activity>,
    pub(crate) friendship: Friendship,
    /// What they are called in the space.
    pub(crate) nickname: Option<String>,
    pub(crate) roles: Vec<Held>,
    pub(crate) owner: Option<Owner>,
    pub(crate) can_edit_roles: bool,
}

/// Everything about somebody, as in this space if there is one. Whoever is not known is
/// asked for. Neither of the two may change: whoever shows it has a key.
pub(crate) fn use_facts(id: UserId, space: Option<SpaceId>) -> Option<Facts> {
    let api = use_api();
    let desk = use_desk();
    let facts = use_view(move |world| {
        let user = world.person(id)?.clone();
        let space = space.and_then(|space| world.space(space));
        let space = space.filter(|space| space.members.contains_key(&id));
        let member = space.and_then(|space| space.members.get(&id));
        let roles = space.map_or_default(|space| space.roles_of(id));
        let owner = space.filter(|space| space.space.owner_id == id);
        Some(Facts {
            activities: world.activities(id).to_vec(),
            friendship: world.friendship(id),
            nickname: member.and_then(|member| member.nickname.clone()),
            roles: roles
                .into_iter()
                .filter(|role| !role.is_everyone)
                .map(|role| Held {
                    id: role.id,
                    name: role.name.clone(),
                    color: role.color.clone(),
                })
                .collect(),
            owner: owner.map(|space| Owner {
                title: space.space.owner_title.clone(),
                color: owner_color(space),
            }),
            can_edit_roles: space.is_some_and(|space| world.rights_over(space.space.id, id).roles),
            user,
        })
    });
    let facts = facts.flatten();
    let is_known = facts.is_some();
    use_future(move || async move {
        let api = api.peek().clone();
        if let Some(api) = api.filter(|_| !is_known)
            && let Ok(user) = api.user(id).await
        {
            desk.change(|world| {
                world.person_met(user);
                Vec::new()
            });
        }
    });
    facts
}

/// What one has in common with somebody, `None` until the server said it. Nothing if it does
/// not say.
pub(crate) fn use_mutuals(id: UserId) -> Option<Mutuals> {
    let api = use_api();
    let mutuals = use_resource(move || async move {
        let api = api.peek().clone();
        match api {
            Some(api) => api.mutuals(id).await.unwrap_or_default(),
            None => Mutuals::default(),
        }
    });
    mutuals.cloned()
}

/// The picture above a profile, or the colours of whoever has none.
#[component]
pub(crate) fn Banner(user: User, class: String) -> Element {
    let colors = background(&user);
    rsx! {
        div { class: "relative overflow-hidden {class}", style: "background:{colors}",
            if let Some(banner) = &user.banner {
                img {
                    class: "absolute inset-0 w-full h-full object-cover",
                    src: picture_address(banner),
                    alt: "",
                }
            }
        }
    }
}

fn background(user: &User) -> String {
    let own = user.accent_color.as_deref();
    let own = own.and_then(|color| Some((color.to_owned(), darker(color)?)));
    let (from, to) = own.unwrap_or_else(|| {
        let colors = person_gradient(&user.id.to_string(), user.avatar_color.as_deref());
        (colors.from.to_owned(), colors.to.to_owned())
    });
    format!("linear-gradient(135deg, {from}{STRENGTH}, {to}{STRENGTH})")
}

/// Nothing for what is not `#rrggbb`.
fn darker(color: &str) -> Option<String> {
    let digits = color.strip_prefix('#').filter(|it| it.len() == 6)?;
    let part = |at: usize| {
        let part = u8::from_str_radix(digits.get(at..at + 2)?, 16).ok()?;
        Some(part.saturating_sub(DARKER))
    };
    Some(format!("#{:02x}{:02x}{:02x}", part(0)?, part(2)?, part(4)?))
}

/// What somebody is called in the space. The profile itself keeps the name of the account.
#[component]
pub(crate) fn Nickname(#[props(!optional)] name: Option<String>) -> Element {
    let texts = use_texts();
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        return rsx! {};
    };
    rsx! {
        div { class: "mb-1 text-sm text-txt-secondary",
            {texts.fill("spaces:members.nickname.shownAs", &[("nickname", &name)])}
        }
    }
}

/// The roles somebody has in the space, and first whether they own it.
#[component]
pub(crate) fn Roles(roles: Vec<Held>, #[props(!optional)] owner: Option<Owner>) -> Element {
    const CHIP: &str = "inline-flex items-center gap-1.5 max-w-full min-w-0 px-2 py-[3px] rounded-md bg-tint/[0.05]";
    let texts = use_texts();
    let is_light = use_is_light();
    if roles.is_empty() && owner.is_none() {
        return rsx! {};
    }
    rsx! {
        div {
            Heading { text: texts.get("social:profile.roles") }
            div { class: "flex flex-wrap gap-1.5 mt-1.5",
                if let Some(owner) = owner {
                    {
                        let name = owner.title.unwrap_or_else(|| texts.get("spaces:members.groups.owner"));
                        let color = readable(&owner.color, is_light());
                        rsx! {
                            span { class: CHIP,
                                Crown { name: name.clone() }
                                span {
                                    class: "text-[12px] leading-[1.35] font-medium truncate",
                                    style: "color:{color}",
                                    {name}
                                }
                            }
                        }
                    }
                }
                for role in roles {
                    span { key: "{role.id}", class: CHIP,
                        span {
                            class: "w-2 h-2 rounded-full flex-shrink-0",
                            style: "background-color:{shown_color(&role.color)}",
                        }
                        span { class: "text-[12px] leading-[1.35] text-txt-secondary truncate", {role.name} }
                    }
                }
            }
        }
    }
}

const fn shown_color(color: &str) -> &str {
    if color.is_empty() { NO_COLOR } else { color }
}

/// The name of a part of a profile.
#[component]
pub(crate) fn Heading(text: String) -> Element {
    rsx! {
        span { class: "text-[11px] uppercase tracking-wide font-semibold text-txt-tertiary", {text} }
    }
}

/// What somebody wrote about themselves. Lists, headings and code are only their text, so
/// that it always fits.
#[component]
pub(crate) fn Bio(text: String) -> Element {
    let texts = use_texts();
    let mut lines = Vec::new();
    flatten(&read(&text), &mut lines);
    rsx! {
        div {
            Heading { text: texts.get("social:profile.aboutMe") }
            div { class: "text-[13px] text-txt-secondary mt-1 whitespace-pre-wrap break-words leading-relaxed",
                for (index , line) in lines.iter().enumerate() {
                    div { key: "{index}", {draw(line)} }
                }
            }
        }
    }
}

fn flatten(blocks: &[Block], lines: &mut Vec<Vec<Inline>>) {
    for block in blocks {
        match block {
            Block::Paragraph(line) | Block::Heading(_, line) => lines.push(line.clone()),
            Block::Quote(blocks) => flatten(blocks, lines),
            Block::Code { text, .. } => lines.push(vec![Inline::Text(text.clone())]),
            Block::List { items, .. } => {
                for item in items {
                    flatten(&item.blocks, lines);
                }
            }
            Block::Table(rows) => {
                for row in rows {
                    lines.extend(row.cells.iter().map(|cell| cell.content.clone()));
                }
            }
            Block::Rule => {}
        }
    }
}

fn draw(line: &[Inline]) -> Element {
    rsx! {
        for (index , inline) in line.iter().enumerate() {
            Fragment { key: "{index}",
                match inline {
                    Inline::Text(text) | Inline::Code(text) | Inline::Everyone(text) => rsx! {
                        {with_emojis(text).into_owned()}
                    },
                    Inline::Bold(line) => rsx! {
                        strong { class: "font-semibold text-txt-primary", {draw(line)} }
                    },
                    Inline::Italic(line) => rsx! {
                        em { class: "italic", {draw(line)} }
                    },
                    Inline::Struck(line) => rsx! {
                        del { class: "line-through", {draw(line)} }
                    },
                    Inline::Link { address, content } => rsx! {
                        Link { address: address.clone(), class: "text-accent-primary underline", {draw(content)} }
                    },
                    // It has no place in which people and roles are known.
                    Inline::Picture { .. } | Inline::Person(_) | Inline::Role(_) => rsx! {},
                }
            }
        }
    }
}

/// How many friends and spaces one has in common with somebody.
#[component]
pub(crate) fn Mutual(friends: usize, spaces: usize, #[props(default)] class: String) -> Element {
    let texts = use_texts();
    if friends == 0 && spaces == 0 {
        return rsx! {};
    }
    rsx! {
        div { class: "flex items-center gap-1.5 text-txt-tertiary {class}",
            if friends > 0 {
                span { {texts.count("social:mutuals.friends", friends as u64)} }
            }
            if friends > 0 && spaces > 0 {
                span { "·" }
            }
            if spaces > 0 {
                span { {texts.count("social:mutuals.spaces", spaces as u64)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_of_one_colour_gets_darker() {
        assert_eq!(darker("#ff2810").as_deref(), Some("#d70000"));
        assert_eq!(darker("red"), None);
        assert_eq!(darker("#zzzzzz"), None);
    }

    #[test]
    fn a_bio_keeps_the_text_of_everything() {
        let mut lines = Vec::new();
        flatten(&read("# Hello\n\n- one\n- two\n\n> three"), &mut lines);

        let texts: Vec<_> = lines.into_iter().flatten().collect();
        assert_eq!(
            texts,
            ["Hello", "one", "two", "three"].map(|text| Inline::Text(text.to_owned()))
        );
    }
}
