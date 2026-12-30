//! The own bots: making them, what they show, their tokens, and the spaces they are in.

mod bot;
mod edit;
mod spaces;
mod tokens;

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api};
use veyvox_domain::{
    accounts::{BOTS_MAX, NAME_MAX, NAME_MIN},
    ids::UserId,
};
use veyvox_protocol::bots::Bot;

use self::bot::BotCard;
use super::page::Title;
use crate::{
    account::{Account, use_api},
    host::use_host,
    parts::TextField,
    texts::{Texts, use_texts},
};

/// A button for something ordinary.
const BUTTON: &str = "btn btn-primary";
/// One that does not stand out.
const QUIET: &str = "btn btn-quiet";
/// One for something that cannot be undone.
const DANGER: &str = "btn btn-danger-quiet";

/// A token that was just made. It is shown until somebody says that they have it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NewToken {
    bot: UserId,
    username: String,
    token: String,
}

/// What all parts of the page share. One thing is done after the other.
#[derive(Clone, Copy, PartialEq)]
struct Workshop {
    /// `None` until the server said them.
    bots: Signal<Option<Vec<Bot>>>,
    is_busy: Signal<bool>,
    problem: Signal<Option<String>>,
    new_token: Signal<Option<NewToken>>,
    account: Account,
    texts: Texts,
}

impl Workshop {
    /// Asks the server, and says it at the top of the page if that did not work.
    async fn ask<T, Asked>(mut self, question: impl FnOnce(Api) -> Asked) -> Option<T>
    where
        Asked: Future<Output = Answer<T>>,
    {
        let api = self.account.peek().clone()?;
        self.is_busy.set(true);
        self.problem.set(None);
        let answer = question(api).await;
        self.is_busy.set(false);
        answer
            .inspect_err(|failure| self.problem.set(Some(self.texts.failure(failure))))
            .ok()
    }

    /// Puts a bot in place of what it was.
    fn put(mut self, bot: Bot) {
        if let Some(bots) = &mut *self.bots.write()
            && let Some(old) = bots.iter_mut().find(|old| old.id == bot.id)
        {
            *old = bot;
        }
    }

    fn remove(mut self, id: UserId) {
        if self
            .new_token
            .peek()
            .as_ref()
            .is_some_and(|new| new.bot == id)
        {
            self.new_token.set(None);
        }
        if let Some(bots) = &mut *self.bots.write() {
            bots.retain(|bot| bot.id != id);
        }
    }

    fn show(mut self, bot: &Bot, token: String) {
        self.new_token.set(Some(NewToken {
            bot: bot.id,
            username: bot.username.clone(),
            token,
        }));
    }
}

fn use_workshop() -> Workshop {
    use_context()
}

/// The own bots.
#[component]
pub(super) fn Bots() -> Element {
    let texts = use_texts();
    let account = use_api();
    let workshop = use_context_provider(|| Workshop {
        bots: Signal::new(None),
        is_busy: Signal::new(false),
        problem: Signal::new(None),
        new_token: Signal::new(None),
        account,
        texts,
    });
    let mut bots = workshop.bots;
    use_future(move || async move {
        if let Some(own) = workshop.ask(|api| async move { api.bots().await }).await {
            bots.set(Some(own));
        }
    });
    rsx! {
        div { class: "space-y-5",
            Title {
                title: texts.get("settings:bots.title"),
                hint: texts.get("settings:bots.description"),
            }
            if let Some(problem) = (workshop.problem)() {
                div {
                    role: "alert",
                    class: "note note-danger",
                    {problem}
                }
            }
            if let Some(NewToken { username, token, .. }) = (workshop.new_token)() {
                for token in [token] {
                    Revealed { key: "{token}", username: username.clone(), token }
                }
            }
            Create {}
            div {
                Heading { text: texts.get("settings:bots.list.sectionTitle") }
                if bots.read().as_ref().is_some_and(Vec::is_empty) {
                    div { class: "card p-4 text-sm text-txt-tertiary",
                        {texts.get("settings:bots.list.empty")}
                    }
                }
                div { class: "space-y-3",
                    for bot in bots().unwrap_or_default() {
                        BotCard { key: "{bot.id}", bot }
                    }
                }
            }
        }
    }
}

#[component]
fn Heading(text: String) -> Element {
    rsx! {
        div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5", {text} }
    }
}

/// A token, the only time it can be seen.
#[component]
fn Revealed(username: String, token: String) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut new_token = use_workshop().new_token;
    let mut is_copied = use_signal(|| false);
    let copied = token.clone();
    rsx! {
        div { class: "card p-4 space-y-2",
            div { class: "text-sm font-medium text-txt-primary",
                {texts.fill("settings:bots.token.title", &[("name", &username)])}
            }
            div { class: "text-xs text-txt-tertiary", {texts.get("settings:bots.token.warning")} }
            code { class: "block break-all panel text-xs text-txt-primary select-all",
                {token}
            }
            div { class: "flex gap-2",
                button {
                    r#type: "button",
                    class: BUTTON,
                    onclick: move |_| {
                        host.copy(copied.clone());
                        is_copied.set(true);
                    },
                    if is_copied() {
                        {texts.get("settings:bots.token.copied")}
                    } else {
                        {texts.get("settings:bots.token.copy")}
                    }
                }
                button {
                    r#type: "button",
                    class: QUIET,
                    onclick: move |_| new_token.set(None),
                    {texts.get("settings:bots.token.dismiss")}
                }
            }
        }
    }
}

/// Makes a bot.
#[component]
fn Create() -> Element {
    let texts = use_texts();
    let workshop = use_workshop();
    let mut name = use_signal(String::new);
    let is_ready = !name.read().trim().is_empty() && !(workshop.is_busy)();
    let create = use_callback(move |()| {
        let wanted = name.peek().trim().to_owned();
        if wanted.is_empty() || *workshop.is_busy.peek() {
            return;
        }
        spawn(async move {
            let made = workshop
                .ask(|api| async move { api.create_bot(&wanted).await })
                .await;
            if let Some(made) = made {
                workshop.show(&made.bot, made.token);
                let mut bots = workshop.bots;
                bots.write().get_or_insert_default().push(made.bot);
                name.set(String::new());
            }
        });
    });
    let limits: [veyvox_locale::Value<'_>; 3] =
        [("min", &NAME_MIN), ("max", &NAME_MAX), ("limit", &BOTS_MAX)];
    rsx! {
        div {
            Heading { text: texts.get("settings:bots.create.sectionTitle") }
            div { class: "card p-4 space-y-2",
                div { class: "text-xs text-txt-secondary", {texts.get("settings:bots.create.nameLabel")} }
                div { class: "flex gap-2",
                    TextField {
                        text: name(),
                        most: NAME_MAX,
                        name: texts.get("settings:bots.create.nameLabel"),
                        class: "input-standard flex-1 min-w-0",
                        onchange: move |text: String| name.set(text.to_lowercase()),
                        onkeydown: move |event: KeyboardEvent| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                create.call(());
                            }
                        },
                    }
                    button {
                        r#type: "button",
                        class: BUTTON,
                        disabled: !is_ready,
                        onclick: move |_| create.call(()),
                        {texts.get("settings:bots.create.submit")}
                    }
                }
                div { class: "text-xs text-txt-tertiary",
                    {texts.fill("settings:bots.create.hint", &limits)}
                }
            }
        }
    }
}
