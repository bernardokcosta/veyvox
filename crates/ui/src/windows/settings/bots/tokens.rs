use dioxus::prelude::*;
use veyvox_domain::accounts::{BOT_TOKEN_NAME_MAX, BOT_TOKENS_MAX};
use veyvox_locale::DateStyle;
use veyvox_protocol::bots::{Bot, BotToken, BotTokens};

use super::{BUTTON, DANGER, QUIET, use_workshop};
use crate::{host::now_ms, parts::TextField, texts::use_texts};

/// What programs prove with that they are this bot.
#[component]
pub(super) fn Tokens(
    bot: Bot,
    /// The server did not say them.
    onfail: Callback<()>,
) -> Element {
    let texts = use_texts();
    let workshop = use_workshop();
    let mut tokens = use_signal(|| None::<BotTokens>);
    let mut name = use_signal(String::new);
    let id = bot.id;
    use_future(move || async move {
        let ask = workshop.ask(|api| async move { api.bot_tokens(id).await });
        match ask.await {
            Some(known) => tokens.set(Some(known)),
            None => onfail.call(()),
        }
    });
    let is_full = tokens
        .read()
        .as_ref()
        .is_none_or(|known| known.tokens.len() >= BOT_TOKENS_MAX);
    let is_ready = !is_full && !(workshop.is_busy)();
    let create = use_callback(move |()| {
        if !is_ready {
            return;
        }
        let bot = bot.clone();
        let wanted = name.peek().trim().to_owned();
        spawn(async move {
            let ask = workshop.ask(|api| async move {
                let wanted = Some(wanted.as_str()).filter(|name| !name.is_empty());
                api.create_bot_token(id, wanted).await
            });
            if let Some(new) = ask.await {
                let mut known = tokens.write();
                let known = known.get_or_insert_default();
                known.tokens.push(new.shown);
                // The old one ended with it.
                known.legacy = false;
                name.set(String::new());
                workshop.show(&bot, new.token);
            }
        });
    });
    let note = match &*tokens.read() {
        None => Some("settings:bots.tokens.loading"),
        Some(known) if known.legacy => Some("settings:bots.tokens.legacy"),
        Some(known) if known.tokens.is_empty() => Some("settings:bots.tokens.empty"),
        Some(_) => None,
    };
    let known = tokens.read().clone();
    rsx! {
        div { class: "panel space-y-1.5",
            div { class: "text-xs font-semibold text-txt-tertiary", {texts.get("settings:bots.tokens.title")} }
            if let Some(note) = note {
                div { class: "text-xs text-txt-tertiary", {texts.get(note)} }
            }
            if let Some(known) = known {
                for token in known.tokens {
                    Token {
                        key: "{token.id}",
                        token: token.clone(),
                        onrevoke: move |()| {
                            let token = token.id.clone();
                            async move {
                                let gone = token.clone();
                                let ask = workshop
                                    .ask(|api| async move { api.delete_bot_token(id, &token).await });
                                if ask.await.is_some() && let Some(known) = &mut *tokens.write() {
                                    known.tokens.retain(|token| token.id != gone);
                                }
                            }
                        },
                    }
                }
                div { class: "flex gap-2 pt-1",
                    TextField {
                        text: name(),
                        most: BOT_TOKEN_NAME_MAX,
                        name: texts.get("settings:bots.tokens.nameLabel"),
                        placeholder: texts.get("settings:bots.tokens.namePlaceholder"),
                        class: "input-standard flex-1 min-w-0",
                        onchange: move |text| name.set(text),
                        onkeydown: move |event: KeyboardEvent| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                create.call(());
                            }
                        },
                    }
                    button {
                        r#type: "button",
                        class: "{BUTTON} shrink-0",
                        disabled: !is_ready,
                        onclick: move |_| create.call(()),
                        {texts.get("settings:bots.tokens.create")}
                    }
                }
            }
            div { class: "text-xs text-txt-tertiary",
                {texts.fill("settings:bots.tokens.limitHint", &[("max", &BOT_TOKENS_MAX)])}
            }
        }
    }
}

#[component]
fn Token(token: BotToken, onrevoke: EventHandler<()>) -> Element {
    let texts = use_texts();
    let is_busy = (use_workshop().is_busy)();
    let mut is_sure = use_signal(|| false);
    let date = texts.date(token.created_at, DateStyle::Medium);
    let created = texts.fill("settings:bots.tokens.createdOn", &[("date", &date)]);
    let used = match token.last_used_at {
        Some(at) => {
            let time = texts.ago(at, now_ms());
            texts.fill("settings:bots.tokens.lastUsed", &[("time", &time)])
        }
        None => texts.get("settings:bots.tokens.neverUsed"),
    };
    let name = token.name;
    rsx! {
        div { class: "flex flex-wrap items-center justify-between gap-2",
            div { class: "min-w-0 flex-1",
                div { class: "text-sm text-txt-primary truncate",
                    {name.unwrap_or_else(|| texts.get("settings:bots.tokens.unnamed"))}
                }
                div { class: "text-xs text-txt-tertiary truncate", "{created} · {used}" }
            }
            div { class: "flex flex-wrap shrink-0 gap-1",
                if is_sure() {
                    button {
                        r#type: "button",
                        class: "{QUIET} btn-small",
                        onclick: move |_| is_sure.set(false),
                        {texts.get("settings:bots.actions.cancel")}
                    }
                    button {
                        r#type: "button",
                        class: "{DANGER} btn-small",
                        disabled: is_busy,
                        onclick: move |_| onrevoke.call(()),
                        {texts.get("settings:bots.tokens.confirmRevoke")}
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "{DANGER} btn-small",
                        disabled: is_busy,
                        onclick: move |_| is_sure.set(true),
                        {texts.get("settings:bots.tokens.revoke")}
                    }
                }
            }
        }
    }
}
