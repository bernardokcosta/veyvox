//! The commands of bots in the field: the list over it, the boxes around their values, and
//! how they are given.

mod boxes;
mod choices;
mod giving;
mod popover;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use dioxus::prelude::*;
use veyvox_client::{
    api::Kind,
    commands::{Around, Frame, Listing, Offer, frames, meant, name_in, offer, space},
};
use veyvox_domain::ids::ConversationId;

use self::choices::{Choice, choices};
pub(super) use self::{boxes::Mirror, giving::Given, popover::Popover};
use super::{Talk, draft::Shown, use_talk};
use crate::{
    desk::{Desk, use_desk},
    viewers::{Sight, use_viewers},
};

/// What the list shows, and where somebody is in it.
#[derive(Debug, Clone, PartialEq)]
struct Open {
    offer: Offer,
    selected: usize,
    /// Whether somebody moved in it. Enter sends the command otherwise.
    is_touched: bool,
}

/// What a key did to the list.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Pressed {
    /// Nothing. It is for the field.
    Nothing,
    /// It is done.
    Done,
    /// This is the draft now, with the caret there.
    Wrote(String, usize),
}

/// The commands in the field of one conversation.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Commands {
    desk: Desk,
    talk: Talk,
    sight: Signal<Sight>,
    /// `None` until somebody begins to write one.
    list: Signal<Option<Vec<Listing>>>,
    /// Which question about them is the newest.
    question: Signal<u32>,
    /// The one that was picked. Another bot can have one of the same name.
    picked: Signal<Option<Listing>>,
    open: Signal<Option<Open>>,
    choices: Memo<Vec<Choice>>,
    is_giving: Signal<bool>,
}

/// The commands for the field with this draft in it.
pub(super) fn use_commands(text: Memo<String>) -> Commands {
    let desk = use_desk();
    let talk = use_talk();
    let sight = use_viewers();
    let list = use_signal(|| None::<Vec<Listing>>);
    let open = use_signal(|| None::<Open>);
    let choices = use_memo(move || {
        let known = desk.known.read();
        let (Some(open), Some(list), Some(world)) = (&*open.read(), &*list.read(), &*known) else {
            return Vec::new();
        };
        let sight = sight.read();
        let viewers = sight.of(talk.place);
        choices(&open.offer, &text.read(), list, world, talk.place, viewers)
    });
    Commands {
        desk,
        talk,
        sight,
        list,
        question: use_signal(|| 0),
        picked: use_signal(|| None),
        open,
        choices,
        is_giving: use_signal(|| false),
    }
}

impl Commands {
    const fn place(self) -> ConversationId {
        self.talk.place
    }

    fn kind(self) -> Option<Kind> {
        self.talk.rights.peek().kind
    }

    /// Whom and what a value can name here.
    fn around(self) -> Around {
        let known = self.desk.known.read();
        let sight = self.sight.read();
        let viewers = sight.of(self.place());
        known
            .as_ref()
            .map_or_default(|world| Around::of(world, self.place(), viewers))
    }

    /// Asks which commands there are. What was there before stays until the answer comes.
    async fn load(mut self) {
        let number = *self.question.peek() + 1;
        self.question.set(number);
        let api = self.desk.account.peek().clone();
        let (Some(api), Some(kind)) = (api, self.kind()) else {
            return;
        };
        let commands = api.commands_in((kind, self.place())).await;
        if *self.question.peek() == number {
            let commands = commands.unwrap_or_default();
            self.list
                .set(Some(commands.into_iter().map(Arc::new).collect()));
        }
    }

    /// Somebody changed the draft from `before`, and the caret is at `caret`. Returns both
    /// with the spaces that a command needs.
    pub(super) fn typed(mut self, before: &str, draft: String, caret: usize) -> (String, usize) {
        let is_unknown = self.list.peek().is_none();
        if draft.starts_with('/') && (is_unknown || !before.starts_with('/')) {
            spawn(self.load());
        }

        // What was deleted stays deleted.
        let (draft, caret) = if draft.len() > before.len() {
            self.spaced(draft, caret)
        } else {
            (draft, caret)
        };
        self.open.set(self.offered(&draft, caret));
        (draft, caret)
    }

    /// The draft with the spaces that a command needs, if it is one.
    pub(super) fn spaced(self, draft: String, caret: usize) -> (String, usize) {
        let list = self.list.peek();
        let picked = self.picked.peek();
        match meant(&draft, list.as_deref().unwrap_or_default(), picked.as_ref()) {
            Some(listing) => space(&draft, &listing.command, caret),
            None => (draft, caret),
        }
    }

    /// The commands arrived while somebody writes. Reads the list, to run each time it is
    /// another.
    pub(super) fn arrived(self, draft: &str, caret: usize) -> Option<(String, usize)> {
        if self.list.read().is_none() || name_in(draft).is_none() {
            return None;
        }
        let (spaced, caret) = self.spaced(draft.to_owned(), caret);
        (spaced != draft).then_some((spaced, caret))
    }

    fn offered(self, draft: &str, caret: usize) -> Option<Open> {
        if caret != draft.len() || !draft.starts_with('/') {
            return None;
        }
        let list = self.list.peek();
        let list = list.as_deref().unwrap_or_default();
        let picked = self.picked.peek();
        let offer = offer(draft, list, picked.as_ref(), &self.around())?;
        Some(Open {
            offer,
            selected: 0,
            is_touched: false,
        })
    }

    /// Nothing is offered any more, until somebody writes something.
    pub(super) fn close(mut self) {
        if self.open.peek().is_some() {
            self.open.set(None);
        }
    }

    /// Takes the keys that are for the list, if there is one.
    pub(super) fn press(mut self, key: &Key, draft: &str) -> Pressed {
        let Some(open) = self.open.peek().clone() else {
            return Pressed::Nothing;
        };
        let choices = self.choices.peek().clone();
        let Some(last) = choices.len().checked_sub(1) else {
            return Pressed::Nothing;
        };
        let selected = open.selected.min(last);
        let is_command = matches!(open.offer, Offer::Commands { .. });
        let mut go = |selected| {
            self.open.set(Some(Open {
                selected,
                is_touched: true,
                offer: open.offer.clone(),
            }));
            Pressed::Done
        };
        match key {
            Key::Named(NamedKey::ArrowDown) => go((selected + 1).min(last)),
            Key::Named(NamedKey::ArrowUp) => go(selected.saturating_sub(1)),
            Key::Named(NamedKey::Escape) => {
                self.close();
                Pressed::Done
            }
            Key::Named(NamedKey::Tab) => self.pick(&choices[selected], draft),
            Key::Named(NamedKey::Enter) if is_command || open.is_touched => {
                self.pick(&choices[selected], draft)
            }
            _ => Pressed::Nothing,
        }
    }

    /// Writes a row of the list into the draft, and offers what comes after it.
    fn pick(mut self, choice: &Choice, draft: &str) -> Pressed {
        let Some(open) = self.open.peek().clone() else {
            return Pressed::Nothing;
        };
        match (choice, &open.offer) {
            (Choice::Command(row), _) => self.picked.set(Some(Arc::clone(&row.listing))),
            (_, Offer::Steps { listing, .. } | Offer::Options { listing, .. }) => {
                self.picked.set(Some(Arc::clone(listing)));
            }
            _ => {}
        }

        let (draft, caret) = choice.write(draft, &open.offer);
        // After a value nothing is offered, so that Enter sends the command.
        let is_value = matches!(choice, Choice::Value(_));
        let next = (!is_value).then(|| self.offered(&draft, caret));
        self.open.set(next.flatten());
        Pressed::Wrote(draft, caret)
    }

    /// Where the values of a command are in the field, to draw a box around each.
    pub(super) fn frames(self, draft: &str, shown: &Shown) -> Vec<Frame> {
        let list = self.list.read();
        let picked = self.picked.read();
        let Some(listing) = meant(draft, list.as_deref().unwrap_or_default(), picked.as_ref())
        else {
            return Vec::new();
        };
        let around = self.around();
        frames(&shown.text, &listing.command, &shown.units(), Some(&around))
    }
}
