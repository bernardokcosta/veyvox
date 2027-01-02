use dioxus::prelude::*;
use veyvox_client::world::people::Friendship;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_locale::DateStyle;
use veyvox_protocol::{MutualSpace, Mutuals, User};

use crate::{
    calls::SharedScreen,
    games::PlayedGame,
    layers::{Above, Kind},
    parts::{
        Avatar, BotBadge, Icon, Spinner, initial, picture_address, shapes, space_gradient,
        status_text,
    },
    people::{
        Banner, Bio, Facts, Nickname, ProfileActivities, Roles, Step, use_facts, use_mutuals,
        use_people,
    },
    text::emoji::with_emojis,
    texts::use_texts,
};

const PICTURE: u16 = 96;
const HEADING: &str = "text-[11px] uppercase tracking-wide font-semibold text-txt-tertiary";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    About,
    Friends,
    Spaces,
}

/// Everything there is to know about somebody.
#[component]
pub(in super::super) fn Profile(
    user: UserId,
    #[props(!optional)] space: Option<SpaceId>,
) -> Element {
    rsx! {
        // A key counts only in a list: a friend of theirs is another window.
        for user in [user] {
            Whole { key: "{user}", user, space }
        }
    }
}

#[component]
fn Whole(user: UserId, #[props(!optional)] space: Option<SpaceId>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut open = use_signal(|| Page::About);
    let mutuals = use_mutuals(user);
    let Some(facts) = use_facts(user, space) else {
        return rsx! {};
    };
    let close = move |()| people.windows.close();
    let shown = facts.user.clone();
    let friendship = facts.friendship;
    let status = shown.custom_status.clone().filter(|it| !it.is_empty());

    // A program makes no friends.
    let friends = (!shown.is_bot).then_some((
        Page::Friends,
        "social:profile.tabs.mutualFriends",
        mutuals.as_ref().map(|it| it.mutual_friends.len()),
    ));
    let spaces = mutuals.as_ref().map(|it| it.mutual_spaces.len());
    let pages = [(Page::About, "social:profile.tabs.about", None)]
        .into_iter()
        .chain(friends)
        .chain([(Page::Spaces, "social:profile.tabs.mutualSpaces", spaces)]);
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: close,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| close(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": shown.shown_name().to_owned(),
                    class: "relative max-w-lg w-full mx-4 max-h-[calc(100vh-2rem-var(--titlebar-inset))] flex flex-col glass-modal rounded-lg animate-slide-up overflow-hidden",
                    Banner { user: shown.clone(), class: "h-[100px] flex-shrink-0" }
                    button {
                        r#type: "button",
                        "aria-label": texts.get("common:actions.close"),
                        class: "absolute top-2 right-2 w-8 h-8 rounded-full bg-black/40 hover:bg-black/60 flex items-center justify-center transition-colors text-white touch:w-10 touch:h-10",
                        onclick: move |_| close(()),
                        Icon { shape: shapes::CLOSE, size: 16 }
                    }
                    div { class: "px-5 flex-shrink-0 relative",
                        div {
                            class: "inline-flex rounded-full mt-[-52px] mb-2",
                            Avatar {
                                picture: shown.avatar.clone(),
                                name: shown.shown_name().to_owned(),
                                id: user.to_string(),
                                color: shown.avatar_color.clone(),
                                size: PICTURE,
                                status: Some(shown.status),
                                ring: "var(--glass-modal-bg)",
                            }
                        }
                        div { class: "mb-3",
                            Nickname { name: facts.nickname.clone() }
                            div { class: "flex items-center gap-2",
                                span { class: "text-[20px] font-bold leading-tight", {shown.shown_name().to_owned()} }
                                if shown.is_bot {
                                    BotBadge {}
                                }
                            }
                            div { class: "text-[14px] text-txt-tertiary mt-0.5", "@{shown.username}" }
                            if let Some(status) = &status {
                                div { class: "text-[13px] text-txt-secondary italic mt-1",
                                    {with_emojis(status).into_owned()}
                                }
                            }
                            SharedScreen { user, onact: move |()| people.windows.close() }
                            PlayedGame { user, onact: move |()| people.windows.close() }
                        }
                    }
                    div { class: "px-5 flex-shrink-0 border-b border-tint/[0.06]",
                        div { role: "tablist", class: "flex gap-1",
                            for (page , name , count) in pages {
                                button {
                                    key: "{name}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{open() == page}",
                                    class: "inline-flex items-baseline gap-1 px-3 py-2 touch:min-h-10 text-[13px] font-medium rounded-t-lg transition-colors relative",
                                    class: if open() == page { "text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
                                    onclick: move |_| open.set(page),
                                    {texts.get(name)}
                                    if let Some(count) = count {
                                        span { class: "text-[11px] text-txt-tertiary", "({count})" }
                                    }
                                    if open() == page {
                                        div { class: "absolute bottom-0 left-0 right-0 h-[2px] bg-accent-primary rounded-full" }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "flex-1 overflow-y-auto scrollbar-thin p-5 min-h-[200px]",
                        match open() {
                            Page::About => rsx! {
                                About { facts, has_status: status.is_some() }
                            },
                            Page::Friends => rsx! {
                                Friends { mutuals }
                            },
                            Page::Spaces => rsx! {
                                Spaces { mutuals }
                            },
                        }
                    }
                    // Nobody writes to themselves.
                    if friendship != Friendship::Myself {
                        div { class: "flex-shrink-0 px-5 py-3 border-t border-tint/[0.06] flex gap-2",
                            button {
                                r#type: "button",
                                class: "flex-1 py-2 rounded-lg text-[13px] font-medium text-white bg-accent-primary hover:bg-accent-primary/80 transition-colors touch:min-h-10",
                                onclick: move |_| people.write_to(user, move || people.windows.close()),
                                {texts.get("social:profile.sendMessage")}
                            }
                            Steps { steps: Step::with(friendship, &shown) }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn About(facts: Facts, has_status: bool) -> Element {
    let texts = use_texts();
    let bio = facts.user.bio.clone().filter(|bio| !bio.is_empty());
    rsx! {
        div { class: "space-y-4",
            ProfileActivities { activities: facts.activities, has_status }
            if let Some(bio) = bio {
                Bio { text: bio }
            }
            Roles { roles: facts.roles, owner: facts.owner }
            div {
                span { class: HEADING, {texts.get("social:profile.memberSince")} }
                div { class: "text-[13px] text-txt-secondary mt-1",
                    {texts.date(facts.user.created_at, DateStyle::Long)}
                }
            }
        }
    }
}

const fn look(step: &Step) -> (&'static str, &'static str) {
    match step {
        Step::Ask(_) => (
            "social:profile.addFriend",
            "flex-1 text-txt-primary border border-tint/[0.08] bg-tint/[0.06] hover:bg-tint/[0.10] touch:min-h-10",
        ),
        Step::Cancel(_) => (
            "social:request.cancel",
            "flex-1 text-txt-warning border border-txt-warning/30 hover:bg-txt-warning/10",
        ),
        Step::Answer(_, true) => (
            "common:actions.accept",
            "flex-1 text-white bg-accent-primary hover:bg-accent-primary/80",
        ),
        Step::Answer(_, false) => (
            "social:request.ignore",
            "px-3 text-txt-tertiary border border-tint/[0.06] hover:bg-tint/[0.06]",
        ),
        Step::Remove(_) => (
            "social:friend.remove",
            "flex-1 text-txt-danger border border-txt-danger/30 hover:bg-txt-danger/10",
        ),
    }
}

/// What can be done about being friends.
#[component]
fn Steps(steps: Vec<Step>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut is_busy = use_signal(|| false);
    let take = move |step: Step| {
        let Some(api) = people.desk.account.peek().clone() else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            if let Err(failure) = step.take(api).await {
                people.toasts.warn(texts.failure(&failure));
            }
            is_busy.set(false);
        });
    };
    rsx! {
        for (index , step) in steps.into_iter().enumerate() {
            {
                let (name, class) = look(&step);
                rsx! {
                    button {
                        key: "{index}",
                        r#type: "button",
                        class: "py-2 rounded-lg text-[13px] font-medium transition-colors disabled:opacity-50 {class} touch:min-h-10",
                        disabled: is_busy(),
                        onclick: move |_| {
                            let mut take = take;
                            take(step.clone());
                        },
                        if is_busy() {
                            "..."
                        } else {
                            {texts.get(name)}
                        }
                    }
                }
            }
        }
    }
}

const NOTHING: &str = "text-center py-8 text-txt-tertiary text-[13px]";

#[component]
fn Friends(#[props(!optional)] mutuals: Option<Mutuals>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let Some(mutuals) = mutuals else {
        return rsx! {
            Spinner { size: 20, class: "py-8 text-txt-tertiary" }
        };
    };
    let friends: Vec<User> = mutuals.mutual_friends;
    if friends.is_empty() {
        return rsx! {
            div { class: NOTHING, {texts.get("social:mutuals.noFriends")} }
        };
    }
    rsx! {
        div { class: "grid grid-cols-2 gap-2",
            for friend in friends {
                {
                    let id = friend.id;
                    let name = friend.shown_name().to_owned();
                    rsx! {
                        button {
                            key: "{id}",
                            r#type: "button",
                            class: "flex items-center gap-2.5 p-2.5 rounded-lg bg-tint/[0.03] hover:bg-tint/[0.06] border border-tint/[0.04] transition-colors text-left min-w-0",
                            onclick: move |_| people.open_profile(id, None),
                            Avatar {
                                picture: friend.avatar,
                                name: name.clone(),
                                id: id.to_string(),
                                color: friend.avatar_color,
                                size: 40,
                                status: Some(friend.status),
                            }
                            div { class: "min-w-0",
                                div { class: "text-[13px] font-medium text-txt-primary truncate", {name} }
                                div { class: "text-[11px] text-txt-tertiary", {texts.get(status_text(friend.status))} }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Spaces(#[props(!optional)] mutuals: Option<Mutuals>) -> Element {
    let texts = use_texts();
    let Some(mutuals) = mutuals else {
        return rsx! {
            Spinner { size: 20, class: "py-8 text-txt-tertiary" }
        };
    };
    if mutuals.mutual_spaces.is_empty() {
        return rsx! {
            div { class: NOTHING, {texts.get("social:mutuals.noSpaces")} }
        };
    }
    rsx! {
        div { class: "space-y-1",
            for space in mutuals.mutual_spaces {
                Shared { key: "{space.id}", space }
            }
        }
    }
}

#[component]
fn Shared(space: MutualSpace) -> Element {
    let people = use_people();
    let id = space.id;
    let colors = space_gradient(&id.to_string(), space.avatar_color.as_deref());
    rsx! {
        button {
            r#type: "button",
            class: "flex items-center gap-3 w-full p-2.5 rounded-lg hover:bg-tint/[0.06] transition-colors text-left",
            onclick: move |_| {
                people.go_to_space(id);
                people.windows.close();
            },
            if let Some(icon) = &space.icon {
                img {
                    class: "w-8 h-8 rounded-lg object-cover flex-shrink-0",
                    src: picture_address(icon),
                    alt: "",
                }
            } else {
                div {
                    class: "w-8 h-8 rounded-lg flex items-center justify-center text-[13px] font-semibold text-white flex-shrink-0",
                    style: "background:linear-gradient(135deg, {colors.from}, {colors.to})",
                    {initial(&space.name)}
                }
            }
            span { class: "text-[13px] font-medium text-txt-primary truncate min-w-0", {space.name} }
        }
    }
}
