//! A command on its way to its bot.

use dioxus::prelude::*;
use tokio::sync::oneshot;
use veyvox_client::{
    api::Failure,
    commands::{Listing, Order, Unfinished, given, named},
};
use veyvox_protocol::ErrorCode;

use super::Commands;
use crate::{talk::drafts::Drafts, texts::Texts};

/// What became of a draft that somebody sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::talk) enum Given {
    /// It is no command, but a message.
    Nothing,
    /// It is a command that cannot be given yet, and stays as it is.
    Kept,
    /// Its bot has it, and the field is empty.
    Done,
    /// It was refused. This is the draft again, with what was written since after it.
    Back(String),
}

impl Commands {
    /// Whether a draft can be a command, and there is none on its way.
    pub(in crate::talk) fn may_be_given(draft: &str) -> bool {
        given(draft.trim()).is_some()
    }

    /// Gives the draft to its bot, if it is a command. `clear` empties the field. The command
    /// goes on its way even if somebody leaves the conversation, but nothing else does.
    pub(in crate::talk) async fn give(mut self, drafts: Drafts, clear: Callback<()>) -> Given {
        // An Enter while the one before is still on its way does nothing.
        if *self.is_giving.peek() {
            return Given::Kept;
        }
        self.is_giving.set(true);
        let given = self.try_to_give(drafts, clear).await;
        self.is_giving.set(false);
        given
    }

    async fn try_to_give(mut self, drafts: Drafts, clear: Callback<()>) -> Given {
        // It can be pasted and sent before the commands are there.
        if self.list.peek().is_none() {
            self.load().await;
        }
        let written = drafts.peek(self.place()).text;
        let draft = written.trim();
        let Some(listing) = self.given(draft) else {
            return Given::Nothing;
        };
        let Some(kind) = self.kind() else {
            return Given::Kept;
        };
        let texts = self.desk.texts;
        let order = Order::read(
            draft,
            &listing.command,
            (kind, self.place()),
            &self.around(),
        );
        let order = match order {
            Ok(order) => order,
            Err(unfinished) => {
                self.desk.toasts.warn(why_unfinished(texts, &unfinished));
                return Given::Kept;
            }
        };
        let Some(api) = self.desk.account.peek().clone() else {
            return Given::Kept;
        };

        self.picked.set(None);
        clear.call(());
        let (done, wait) = oneshot::channel();
        let (desk, place) = (self.desk, self.place());
        desk.spawn(async move {
            let given = match api.give_command(&order).await {
                Ok(_) => Given::Done,
                Err(failure) => {
                    let since = drafts.peek(place).text;
                    let gap = if since.is_empty() { "" } else { "\n" };
                    let back = format!("{written}{gap}{since}");
                    drafts.write(place, back.clone());
                    desk.toasts.warn(why_refused(texts, &failure));
                    Given::Back(back)
                }
            };
            // Nobody waits if the conversation was left.
            let _ = done.send(given);
        });
        wait.await.unwrap_or(Given::Done)
    }

    fn given(self, draft: &str) -> Option<Listing> {
        let list = self.list.peek();
        let picked = self.picked.peek();
        let commands = list.as_deref().unwrap_or_default();
        named(given(draft)?, commands, picked.as_ref()).cloned()
    }
}

fn why_unfinished(texts: Texts, unfinished: &Unfinished) -> String {
    match unfinished {
        Unfinished::Step(names) => texts.fill(
            "chat:commands.chooseSubcommand",
            &[("names", &names.join(", "))],
        ),
        Unfinished::Extra(text) => texts.fill("chat:commands.extraText", &[("text", text)]),
    }
}

/// The server names the value it refused. What is wrong with it, it only says in English.
fn why_refused(texts: Texts, failure: &Failure) -> String {
    let field = match failure {
        Failure::Refused(refusal) if refusal.code == Some(ErrorCode::ValidationFailed) => {
            refusal.details.get("field").and_then(|it| it.as_str())
        }
        _ => None,
    };
    match field.map(|field| (field, field.strip_prefix("options."))) {
        Some((_, Some(option))) => {
            texts.fill("chat:commands.invalidOption", &[("option", &option)])
        }
        Some(("subcommand", None)) => texts.get("chat:commands.subcommandRefused"),
        _ => texts.failure(failure),
    }
}
