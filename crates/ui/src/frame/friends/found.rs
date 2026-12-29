//! Somebody who was found, on a card.

use dioxus::prelude::*;
use veyvox_client::world::people::Friendship;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Stranger, User};

use crate::{
    account::use_view,
    parts::{Avatar, BotBadge, person_gradient, picture_address},
    people::{Mutual, Step, use_people},
    text::emoji::with_emojis,
    texts::use_texts,
};

/// Somebody who was found.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Found {
    pub(super) id: UserId,
    username: String,
    name: String,
    picture: Option<String>,
    color: Option<String>,
    banner: Option<String>,
    bio: Option<String>,
    is_bot: bool,
    friends: usize,
    spaces: usize,
}

impl From<Stranger> for Found {
    fn from(it: Stranger) -> Self {
        let name = it.display_name.filter(|name| !name.is_empty());
        Self {
            id: it.id,
            name: name.unwrap_or_else(|| it.username.clone()),
            username: it.username,
            picture: it.avatar,
            color: it.avatar_color,
            banner: it.banner,
            bio: it.bio.filter(|bio| !bio.is_empty()),
            is_bot: it.is_bot,
            friends: it.mutual_friend_count,
            spaces: it.mutual_space_count,
        }
    }
}

impl From<User> for Found {
    fn from(it: User) -> Self {
        Self {
            id: it.id,
            name: it.shown_name().to_owned(),
            username: it.username,
            picture: it.avatar,
            color: it.avatar_color,
            banner: it.banner,
            bio: it.bio.filter(|bio| !bio.is_empty()),
            is_bot: it.is_bot,
            friends: 0,
            spaces: 0,
        }
    }
}

const BUTTON: &str =
    "py-1.5 text-[13px] font-medium rounded transition-colors disabled:opacity-50 touch:min-h-10";

#[component]
pub(super) fn FoundCard(person: Found) -> Element {
    let people = use_people();
    let id = person.id;
    let open = move |_| people.open_profile(id, None);
    let colors = person_gradient(&id.to_string(), person.color.as_deref());
    rsx! {
        div { class: "bg-surface-channel rounded-lg border border-border-soft hover:border-border-hard overflow-hidden flex flex-col transition-colors",
            div {
                class: "h-24 relative overflow-hidden",
                style: "background:linear-gradient(135deg, {colors.from}, {colors.to})",
                if let Some(banner) = &person.banner {
                    img {
                        class: "absolute inset-0 w-full h-full object-cover",
                        src: picture_address(banner),
                        alt: "",
                    }
                }
                div {
                    class: "absolute bottom-0 inset-x-0 h-12",
                    style: "background:linear-gradient(to top, rgb(var(--bg-channel) / 0.9), transparent)",
                }
            }
            div { class: "relative px-4 -mt-7 z-10",
                button {
                    r#type: "button",
                    class: "flex w-12 h-12 rounded-full ring-[3px] ring-surface-channel shadow-lg",
                    onclick: open,
                    Avatar {
                        picture: person.picture,
                        name: person.name.clone(),
                        id: id.to_string(),
                        color: person.color,
                        size: 48,
                    }
                }
            }
            div { class: "px-4 pt-1.5 pb-3.5 flex flex-col flex-1",
                button {
                    r#type: "button",
                    class: "text-left group min-w-0",
                    onclick: open,
                    div { class: "flex items-center gap-1.5 min-w-0",
                        h3 { class: "text-[14px] font-bold text-txt-primary truncate group-hover:underline",
                            {person.name}
                        }
                        if person.is_bot {
                            BotBadge {}
                        }
                    }
                    p { class: "text-[12px] text-txt-tertiary truncate", "@{person.username}" }
                }
                if let Some(bio) = &person.bio {
                    p { class: "text-[12px] text-txt-secondary line-clamp-2 mt-1.5",
                        {with_emojis(bio).into_owned()}
                    }
                }
                div { class: "flex-1" }
                if person.friends > 0 || person.spaces > 0 {
                    Mutual {
                        friends: person.friends,
                        spaces: person.spaces,
                        class: "text-[11px] mt-2 mb-2.5",
                    }
                } else {
                    div { class: "mt-2" }
                }
                Next { id, username: person.username, is_bot: person.is_bot }
            }
        }
    }
}

/// What can be done with somebody who was found.
#[component]
fn Next(id: UserId, username: String, is_bot: bool) -> Element {
    let texts = use_texts();
    let people = use_people();
    let friendship = use_view(move |world| world.friendship(id));
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let take = move |step: Step| {
        let Some(api) = people.desk.account.peek().clone() else {
            return;
        };
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            if let Err(failure) = step.take(api).await {
                problem.set(Some(texts.failure(&failure)));
            }
            is_busy.set(false);
        });
    };
    let label = |busy: &str, idle: &str| texts.get(if is_busy() { busy } else { idle });
    rsx! {
        if let Some(problem) = problem() {
            div { class: "text-[11px] text-txt-danger mb-1.5 truncate", {problem} }
        }
        match friendship {
            Some(Friendship::None) if !is_bot => rsx! {
                button {
                    r#type: "button",
                    class: "w-full bg-accent-primary hover:bg-accent-primary-hover text-white {BUTTON}",
                    disabled: is_busy(),
                    onclick: move |_| {
                        let mut take = take;
                        take(Step::Ask(username.clone()));
                    },
                    {label("social:request.sending", "social:request.send")}
                }
            },
            Some(Friendship::Asked(request)) => rsx! {
                button {
                    r#type: "button",
                    class: "w-full bg-accent-amber/15 hover:bg-accent-amber/25 text-accent-amber {BUTTON}",
                    disabled: is_busy(),
                    onclick: move |_| {
                        let mut take = take;
                        take(Step::Cancel(request));
                    },
                    {label("social:request.cancelling", "social:request.pending")}
                }
            },
            Some(Friendship::Asks(request)) => rsx! {
                div { class: "flex gap-2",
                    for (is_yes , name , class) in [
                        (true, "common:actions.accept", "bg-status-online/20 hover:bg-status-online/30 text-status-online"),
                        (false, "common:actions.decline", "bg-accent-rose/15 hover:bg-accent-rose/25 text-accent-rose"),
                    ]
                    {
                        button {
                            key: "{is_yes}",
                            r#type: "button",
                            class: "flex-1 {class} {BUTTON}",
                            disabled: is_busy(),
                            onclick: move |_| {
                                let mut take = take;
                                take(Step::Answer(request, is_yes));
                            },
                            {texts.get(name)}
                        }
                    }
                }
            },
            Some(Friendship::Friends) => rsx! {
                button {
                    r#type: "button",
                    class: "w-full bg-accent-mint/15 hover:bg-accent-mint/25 text-accent-mint {BUTTON}",
                    onclick: move |_| people.write_to(id, || {}),
                    {texts.get("social:friend.message")}
                }
            },
            Some(Friendship::Myself | Friendship::None) | None => rsx! {},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_no_other_name_is_shown_with_the_one_they_sign_in_with() {
        let stranger = serde_json::json!({
            "id": "2", "username": "bob", "displayName": "", "avatar": null, "banner": null,
            "avatarColor": null, "bio": "", "status": "online", "customStatus": null,
            "createdAt": 0, "isBot": false, "mutualFriendCount": 1, "mutualSpaceCount": 2,
            "relationship": "none",
        });
        let found = Found::from(serde_json::from_value::<Stranger>(stranger).unwrap());
        assert_eq!((found.name.as_str(), found.bio), ("bob", None));
        assert_eq!((found.friends, found.spaces), (1, 2));
    }
}
