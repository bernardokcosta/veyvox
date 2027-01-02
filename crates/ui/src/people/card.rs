//! The small profile, next to whoever it is about.

use dioxus::prelude::*;
use veyvox_client::world::people::Friendship;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_locale::DateStyle;

use super::{
    Banner, Bio, Mutual, Nickname, ProfileActivities, Roles, profile::Heading, use_facts,
    use_mutuals, use_people,
};
use crate::{
    calls::SharedScreen,
    games::PlayedGame,
    layers::{Align, At, Floating, Side},
    parts::{Avatar, BotBadge},
    text::emoji::with_emojis,
    texts::use_texts,
    windows::Window,
};

const PICTURE: u16 = 80;
const BUTTON: &str =
    "w-full py-2 rounded-lg text-[13px] font-medium transition-colors touch:min-h-10";

#[component]
pub(crate) fn Card(
    user: UserId,
    #[props(!optional)] space: Option<SpaceId>,
    at: At,
    side: Side,
    onclose: Callback<()>,
    /// What can be changed right here, on the own one.
    children: Option<Element>,
) -> Element {
    let texts = use_texts();
    let people = use_people();
    let facts = use_facts(user, space);
    let mutuals = use_mutuals(user);
    let Some(facts) = facts else {
        return rsx! {};
    };

    let shown = facts.user;
    let name = shown.shown_name().to_owned();
    let is_me = facts.friendship == Friendship::Myself;
    let status = shown.custom_status.clone().filter(|it| !it.is_empty());
    let has_status = status.is_some();
    let bio = shown.bio.clone().filter(|bio| !bio.is_empty());
    let has_roles = !facts.roles.is_empty() || facts.owner.is_some();
    let open_profile = move || {
        onclose.call(());
        people.open_profile(user, space);
    };
    rsx! {
        Floating {
            at,
            side,
            align: Align::Start,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": shown.shown_name().to_owned(),
                class: "w-[340px] max-h-[calc(100vh-32px)] overflow-y-auto scrollbar-thin rounded-[12px] animate-fade-in select-none glass-modal",
                Banner { user: shown.clone(), class: "h-[80px] rounded-t-[12px]" }
                div { class: "px-4 pb-4 relative",
                    div {
                        class: "inline-flex mt-[-44px] mb-3 rounded-full cursor-pointer",
                        onclick: move |_| open_profile(),
                        Avatar {
                            picture: shown.avatar.clone(),
                            name: name.clone(),
                            id: user.to_string(),
                            color: shown.avatar_color.clone(),
                            size: PICTURE,
                            status: Some(shown.status),
                            ring: "var(--glass-ring)",
                        }
                    }
                    div {
                        Nickname { name: facts.nickname }
                        div { class: "flex items-center gap-2",
                            span { class: "text-[16px] font-semibold leading-tight", {name} }
                            if shown.is_bot {
                                BotBadge {}
                            }
                        }
                        div { class: "text-[13px] text-txt-tertiary", "@{shown.username}" }
                        if let Some(status) = status {
                            div { class: "text-[13px] text-txt-secondary italic mt-1",
                                {with_emojis(&status).into_owned()}
                            }
                        }
                    }
                    SharedScreen { user, onact: onclose }
                    PlayedGame { user, onact: onclose }
                    if let Some(children) = children {
                        Line {}
                        {children}
                    }
                    ProfileActivities { activities: facts.activities, has_status }
                    if let Some(bio) = bio {
                        Line {}
                        Bio { text: bio }
                    }
                    if has_roles {
                        Line {}
                        Roles { roles: facts.roles, owner: facts.owner }
                    }
                    Line {}
                    div { class: "space-y-1.5",
                        div { class: "flex items-baseline gap-2 h-6 leading-6",
                            Heading { text: texts.get("social:profile.memberSince") }
                            span { class: "text-[12px] text-txt-secondary",
                                {texts.date(shown.created_at, DateStyle::Medium)}
                            }
                        }
                        if let Some(mutuals) = mutuals {
                            Mutual {
                                friends: mutuals.mutual_friends.len(),
                                spaces: mutuals.mutual_spaces.len(),
                                class: "text-[12px]",
                            }
                        }
                    }
                    if !is_me {
                        button {
                            r#type: "button",
                            class: "{BUTTON} mt-3 text-txt-primary bg-tint/[0.06] hover:bg-tint/[0.10] border border-tint/[0.08]",
                            onclick: move |_| people.write_to(user, move || onclose.call(())),
                            {texts.get("social:profile.sendMessage")}
                        }
                    }
                    if let Some(space) = space.filter(|_| facts.can_edit_roles) {
                        button {
                            r#type: "button",
                            class: "{BUTTON} mt-1.5 text-txt-secondary hover:text-txt-primary bg-transparent hover:bg-tint/[0.04]",
                            onclick: move |_| {
                                onclose.call(());
                                people.windows.open(Window::MemberRoles(space, user));
                            },
                            {texts.get("social:profile.editRoles")}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "{BUTTON} mt-1.5 text-txt-tertiary hover:text-txt-secondary bg-transparent hover:bg-tint/[0.04]",
                        onclick: move |_| open_profile(),
                        {texts.get("social:profile.viewFull")}
                    }
                }
            }
        }
    }
}

#[component]
fn Line() -> Element {
    rsx! {
        div { class: "border-t border-tint/[0.06] my-3" }
    }
}
