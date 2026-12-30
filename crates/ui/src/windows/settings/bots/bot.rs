use dioxus::prelude::*;
use veyvox_locale::DateStyle;
use veyvox_protocol::{
    ActivityKind,
    bots::{Bot, BotActivity},
};

use super::{BUTTON, DANGER, QUIET, edit::Edit, spaces::Spaces, tokens::Tokens, use_workshop};
use crate::{
    parts::Avatar,
    texts::{Texts, use_texts},
};

/// What a bot does, as others read it.
fn activity_text(texts: Texts, activity: &BotActivity) -> String {
    let key = match activity.kind {
        ActivityKind::Playing => "settings:bots.status.display.playing",
        ActivityKind::Listening => "settings:bots.status.display.listening",
        ActivityKind::Watching => "settings:bots.status.display.watching",
        ActivityKind::Custom | ActivityKind::Streaming => "settings:bots.status.display.custom",
    };
    texts.fill(key, &[("name", &activity.name)])
}

/// A bot, with everything that can be done with it.
#[component]
pub(super) fn BotCard(bot: Bot) -> Element {
    let mut is_edited = use_signal(|| false);
    let mut shows_spaces = use_signal(|| false);
    let mut shows_tokens = use_signal(|| false);
    let id = bot.id;
    let name = bot.shown_name().to_owned();
    rsx! {
        div {
            class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5 space-y-3",
            "aria-label": name,
            if is_edited() {
                Edit { bot: bot.clone(), onclose: move |()| is_edited.set(false) }
            } else {
                Head { bot: bot.clone() }
                Actions {
                    bot: bot.clone(),
                    shows_spaces,
                    shows_tokens,
                    onedit: move |()| is_edited.set(true),
                }
            }
            if shows_tokens() {
                Tokens { bot, onfail: move |()| shows_tokens.set(false) }
            }
            if shows_spaces() {
                Spaces { bot: id, onfail: move |()| shows_spaces.set(false) }
            }
        }
    }
}

#[component]
fn Head(bot: Bot) -> Element {
    let texts = use_texts();
    let date = texts.date(bot.created_at, DateStyle::Medium);
    let created = texts.fill("settings:bots.list.createdOn", &[("date", &date)]);
    let name = bot.shown_name().to_owned();
    rsx! {
        div { class: "flex items-center gap-3",
            Avatar {
                picture: bot.avatar,
                name: name.clone(),
                id: bot.id.to_string(),
                color: bot.avatar_color,
                size: 40,
            }
            div { class: "min-w-0 flex-1",
                div { class: "text-sm font-medium text-txt-primary truncate", {name} }
                div { class: "text-xs text-txt-tertiary truncate", "@{bot.username} · {created}" }
                if let Some(activity) = &bot.activity {
                    div { class: "text-xs text-txt-secondary truncate", {activity_text(texts, activity)} }
                }
            }
        }
    }
}

#[component]
fn Actions(
    bot: Bot,
    shows_spaces: Signal<bool>,
    shows_tokens: Signal<bool>,
    onedit: Callback<()>,
) -> Element {
    let texts = use_texts();
    let workshop = use_workshop();
    let mut shows_spaces = shows_spaces;
    let mut shows_tokens = shows_tokens;
    let mut is_sure = use_signal(|| false);
    let is_busy = (workshop.is_busy)();
    let id = bot.id;
    let reset = move |_| {
        let bot = bot.clone();
        async move {
            let ask = workshop.ask(|api| async move { api.reset_bot_tokens(id).await });
            if let Some(token) = ask.await {
                shows_tokens.set(false);
                workshop.show(&bot, token);
            }
        }
    };
    let delete = move |_| async move {
        let ask = workshop.ask(|api| async move { api.delete_bot(id).await });
        if ask.await.is_some() {
            workshop.remove(id);
        }
    };
    let opener = |is_open: bool| if is_open { BUTTON } else { QUIET };
    rsx! {
        div { class: "space-y-2",
            div { class: "flex flex-wrap gap-1",
                button {
                    r#type: "button",
                    class: QUIET,
                    disabled: is_busy,
                    onclick: move |_| onedit.call(()),
                    {texts.get("settings:bots.actions.edit")}
                }
                button {
                    r#type: "button",
                    class: opener(shows_spaces()),
                    "aria-expanded": "{shows_spaces}",
                    disabled: is_busy,
                    onclick: move |_| shows_spaces.toggle(),
                    {texts.get("settings:bots.actions.addToServer")}
                }
                button {
                    r#type: "button",
                    class: opener(shows_tokens()),
                    "aria-expanded": "{shows_tokens}",
                    disabled: is_busy,
                    onclick: move |_| shows_tokens.toggle(),
                    {texts.get("settings:bots.actions.tokens")}
                }
            }
            div { class: "flex flex-wrap items-center gap-1 border-t border-tint/[0.04] pt-2",
                button {
                    r#type: "button",
                    class: QUIET,
                    disabled: is_busy,
                    onclick: reset,
                    {texts.get("settings:bots.actions.regenerate")}
                }
                div { class: "flex flex-wrap gap-1 ml-auto",
                    if is_sure() {
                        button {
                            r#type: "button",
                            class: QUIET,
                            onclick: move |_| is_sure.set(false),
                            {texts.get("settings:bots.actions.cancel")}
                        }
                        button {
                            r#type: "button",
                            class: DANGER,
                            disabled: is_busy,
                            onclick: delete,
                            {texts.get("settings:bots.actions.confirmDelete")}
                        }
                    } else {
                        button {
                            r#type: "button",
                            class: DANGER,
                            disabled: is_busy,
                            onclick: move |_| is_sure.set(true),
                            {texts.get("settings:bots.actions.delete")}
                        }
                    }
                }
            }
        }
    }
}
