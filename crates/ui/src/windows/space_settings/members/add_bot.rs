use std::{convert::Infallible, time::Duration};

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_domain::{ids::SpaceId, permissions::Permissions};
use veyvox_protocol::bots::{Bot, FoundBot};

use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    layers::{Dialog, Width},
    parts::Avatar,
    texts::use_texts,
    windows::{
        permissions::{Checklist, unheld_of},
        space_parts::{Failed, Field},
    },
};

/// The server does not look for less.
const SEARCH_LEAST: usize = 2;
const SEARCH_MOST: usize = 100;
/// How long nobody writes before it is looked for.
const PAUSE: Duration = Duration::from_millis(300);

/// What was found, for the words it was looked for.
#[derive(Debug, Clone, PartialEq)]
enum Found {
    /// There is nothing to look for.
    Nothing,
    Searching,
    Bots(Vec<FoundBot>),
}

/// A bot and what it will be allowed.
#[derive(Debug, Clone, PartialEq)]
struct Review {
    bot: Bot,
    ticked: Permissions,
}

fn shown_name(bot: &Bot) -> String {
    bot.display_name.as_ref().unwrap_or(&bot.username).clone()
}

/// Finds a bot of somebody and adds it to a space. What it asks for is shown first.
#[component]
pub(super) fn AddBot(space: SpaceId, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let api = use_api();
    let desk = use_desk();
    let mut review = use_signal(|| None::<Review>);
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let held = use_view(move |world| world.space(space).map(|space| space.my_permissions));
    let held = held.flatten().unwrap_or_default();
    let add = use_callback(move |(bot, can): (Bot, Permissions)| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.add_bot(bot.id, space, Some(can)).await {
                Ok(()) => {
                    // It came with a role.
                    if let Ok(space) = api.space(space).await {
                        desk.change(|world| world.space_joined(space));
                    }
                    onclose.call(());
                }
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_busy.set(false);
                }
            }
        });
    });
    let choose = move |bot: Bot| {
        let asked = bot.requested_permissions;
        if asked.is_empty() {
            add.call((bot, asked));
            return;
        }
        problem.set(None);
        review.set(Some(Review {
            ticked: asked.difference(unheld_of(held, asked)),
            bot,
        }));
    };
    let Some(shown) = review() else {
        return rsx! {
            Dialog {
                title: Some(texts.get("spaces:settings.members.botInvite.title")),
                width: Width::Normal,
                onclose,
                Search {
                    is_busy: is_busy(),
                    problem: problem(),
                    onsearch: move |()| problem.set(None),
                    onchoose: choose,
                }
            }
        };
    };
    let name = shown_name(&shown.bot);
    let asked = shown.bot.requested_permissions;
    let locked = unheld_of(held, asked);
    let ticked = shown.ticked;
    let bot = shown.bot;
    rsx! {
        Dialog {
            title: Some(texts.fill("spaces:settings.members.botInvite.permissionsTitle", &[("name", &name)])),
            width: Width::Normal,
            onclose,
            div { class: "space-y-3",
                div { class: "text-sm text-txt-secondary",
                    {texts.get("spaces:settings.members.botInvite.permissionsIntro")}
                }
                div { class: "max-h-72 overflow-y-auto scrollbar-thin rounded-lg bg-tint/[0.02] p-3",
                    Checklist {
                        offered: asked,
                        ticked,
                        locked,
                        is_off: is_busy(),
                        onchange: move |ticked| {
                            if let Some(review) = &mut *review.write() {
                                review.ticked = ticked;
                            }
                        },
                    }
                }
                if !locked.is_empty() {
                    div { class: "text-xs text-txt-tertiary",
                        {texts.get("spaces:settings.members.botInvite.permissionsUnheld")}
                    }
                }
                if ticked.is_empty() {
                    div { class: "text-xs text-txt-tertiary",
                        {texts.get("spaces:settings.members.botInvite.permissionsNone")}
                    }
                }
                if let Some(problem) = problem() {
                    Failed { text: problem }
                }
                div { class: "flex justify-end gap-2",
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 rounded-md text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50 touch:min-h-10",
                        disabled: is_busy(),
                        onclick: move |_| {
                            problem.set(None);
                            review.set(None);
                        },
                        {texts.get("spaces:settings.members.botInvite.back")}
                    }
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 rounded-md text-sm font-medium bg-accent-primary hover:bg-accent-primary/80 text-white transition-colors disabled:opacity-50 touch:min-h-10",
                        disabled: is_busy(),
                        onclick: move |_| add.call((bot.clone(), ticked)),
                        if is_busy() {
                            {texts.get("spaces:settings.members.botInvite.adding")}
                        } else {
                            {texts.get("spaces:settings.members.botInvite.add")}
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Search(
    is_busy: bool,
    problem: Option<String>,
    onsearch: Callback<()>,
    onchoose: Callback<Bot>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut words = use_signal(String::new);
    let mut found = use_signal(|| Found::Nothing);
    let mut failed = use_signal(|| None::<String>);
    let mut search = use_action(move |words: String| async move {
        if words.len() < SEARCH_LEAST {
            found.set(Found::Nothing);
            return Ok::<(), Infallible>(());
        }
        sleep(PAUSE).await;
        let Some(api) = api.peek().clone() else {
            return Ok(());
        };
        found.set(Found::Searching);
        match api.find_bots(&words).await {
            Ok(bots) => found.set(Found::Bots(bots)),
            Err(failure) => {
                found.set(Found::Nothing);
                failed.set(Some(texts.failure(&failure)));
            }
        }
        Ok(())
    });
    rsx! {
        div { class: "space-y-3",
            Field {
                text: words(),
                name: texts.get("spaces:settings.members.botInvite.searchPlaceholder"),
                placeholder: texts.get("spaces:settings.members.botInvite.searchPlaceholder"),
                most: SEARCH_MOST,
                class: "input-search w-full py-2 text-[14px]",
                is_first: true,
                onchange: move |text: String| {
                    failed.set(None);
                    onsearch.call(());
                    // The search before is given up.
                    search.call(text.trim().to_owned());
                    words.set(text);
                },
            }
            div { class: "p-2 bg-tint/[0.03] border border-tint/10 rounded text-xs text-txt-secondary",
                {texts.get("spaces:settings.members.botInvite.warning")}
            }
            if let Some(problem) = problem.or_else(&*failed) {
                Failed { text: problem }
            }
            match found() {
                Found::Nothing => rsx! {},
                Found::Searching => rsx! {
                    div { class: "text-xs text-txt-tertiary", {texts.get("spaces:settings.members.botInvite.searching")} }
                },
                Found::Bots(bots) if bots.is_empty() => rsx! {
                    div { class: "text-xs text-txt-tertiary", {texts.get("spaces:settings.members.botInvite.noResults")} }
                },
                Found::Bots(bots) => rsx! {
                    div { class: "space-y-1 max-h-64 overflow-y-auto scrollbar-thin",
                        for found in bots {
                            FoundRow { key: "{found.bot.id}", is_busy, onchoose, found }
                        }
                    }
                },
            }
        }
    }
}

#[component]
fn FoundRow(found: FoundBot, is_busy: bool, onchoose: Callback<Bot>) -> Element {
    let texts = use_texts();
    let FoundBot {
        bot,
        owner_username,
    } = found;
    let name = shown_name(&bot);
    let about = match owner_username {
        Some(owner) => {
            let named = [("owner", &owner as &dyn std::fmt::Display)];
            let owner = texts.fill("spaces:settings.members.botInvite.owner", &named);
            format!("{} · {owner}", bot.username)
        }
        None => bot.username.clone(),
    };
    rsx! {
        div { class: "flex items-center justify-between gap-3 px-2 py-1.5 rounded-md hover:bg-tint/[0.03]",
            div { class: "flex items-center gap-3 min-w-0",
                Avatar {
                    picture: bot.avatar.clone(),
                    name: name.clone(),
                    id: "{bot.id}",
                    color: bot.avatar_color.clone(),
                    size: 40,
                }
                div { class: "min-w-0",
                    div { class: "text-sm text-txt-primary truncate", {name} }
                    div { class: "text-xs text-txt-tertiary truncate", {about} }
                }
            }
            button {
                r#type: "button",
                class: "px-3 py-1 rounded-md border border-tint/10 text-xs font-medium text-txt-secondary hover:text-txt-primary transition-colors disabled:opacity-50 touch:min-h-10",
                disabled: is_busy,
                onclick: move |_| onchoose.call(bot.clone()),
                {texts.get("spaces:settings.members.botInvite.add")}
            }
        }
    }
}
