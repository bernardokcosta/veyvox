//! Reading and writing in a conversation.

use veyvox_domain::ids::{ConversationId, ItemId, MessageId};
use veyvox_protocol::{Author, ClientEvent, ErrorCode, Message};

use super::{
    Need, World, deliver,
    history::{History, Window},
    outbox::{Outgoing, Unsent, UploadId},
    typing::Typist,
};
use crate::api::{Failure, Kind};

impl World {
    /// What a conversation is, if it is one the account sees.
    #[must_use]
    pub fn kind(&self, id: ConversationId) -> Option<Kind> {
        if self.homes.contains_key(&id) {
            Some(Kind::Channel)
        } else {
            self.conversations.contains_key(&id).then_some(Kind::Direct)
        }
    }

    /// The messages of a conversation. `None` until somebody looks at it.
    #[must_use]
    pub fn history(&self, id: ConversationId) -> Option<&History> {
        self.histories.get(id)
    }

    /// Somebody opened a conversation whose messages are there. A new session goes on with the one
    /// that was opened last, and the others are forgotten first.
    pub fn come_to(&mut self, id: ConversationId) {
        self.histories.come_to(id);
    }

    /// Looks at a part of a conversation, which is asked for if it is not there.
    pub fn look(&mut self, id: ConversationId, window: Window) -> Vec<Need> {
        match self.kind(id) {
            Some(kind) if self.histories.ask(id, window) => {
                vec![Need::Messages { kind, id, window }]
            }
            _ => Vec::new(),
        }
    }

    /// What [`Need::Messages`] asked for, or `None` if it cannot be had.
    pub fn messages_loaded(
        &mut self,
        id: ConversationId,
        window: Window,
        answer: Option<Vec<Message>>,
    ) {
        for message in answer.iter().flatten() {
            // Whoever is known already is known better than from here.
            if let Author::Account(user) = &message.user
                && !self.people.contains_key(&user.id)
            {
                self.meet((**user).clone());
            }
        }
        self.histories.answered(id, window, answer);
    }

    /// Own messages the server does not have yet, in the order they were written.
    pub fn outgoing(&self, id: ConversationId) -> impl Iterator<Item = &Outgoing> {
        self.outbox.of(id)
    }

    /// Sends a message.
    pub fn send(&mut self, message: Outgoing) -> Vec<Need> {
        let delivery = self.outbox.add(message);
        deliver(delivery)
    }

    /// A file of a message is with the server, which calls it `item`.
    pub fn uploaded(&mut self, upload: UploadId, item: ItemId) -> Vec<Need> {
        let delivery = self.outbox.uploaded(upload, item);
        deliver(delivery)
    }

    /// Own messages the server does not have yet, to be written down.
    #[must_use]
    pub fn unsent(&self) -> Vec<Unsent> {
        self.outbox.unsent()
    }

    /// Goes on with messages that were written down. Those to places that are gone are left out.
    pub fn send_unsent(&mut self, unsent: Vec<Unsent>) -> Vec<Need> {
        let mut needs = Vec::new();
        for message in unsent {
            if let Some(kind) = self.kind(message.place()) {
                needs.extend(deliver(self.outbox.go_on(message, kind, self.now_ms)));
            }
        }
        needs
    }

    /// Sends a message again that failed.
    pub fn send_again(&mut self, client_id: &str) -> Vec<Need> {
        let delivery = self.outbox.retry(client_id, self.now_ms);
        deliver(delivery)
    }

    /// Gives up a message that failed.
    pub fn discard(&mut self, client_id: &str) -> Vec<Need> {
        let delivery = self.outbox.discard(client_id);
        deliver(delivery)
    }

    /// How a [`Need::Send`] went.
    pub fn message_sent(&mut self, client_id: &str, answer: Result<Message, Failure>) -> Vec<Need> {
        let delivery = match answer {
            Ok(message) => {
                self.histories.arrived(message.into());
                self.outbox.sent(client_id)
            }
            // It did arrive before, and somebody deleted it since.
            Err(failure) if failure.code() == Some(ErrorCode::MessageNotFound) => {
                self.outbox.sent(client_id)
            }
            Err(failure) => self.outbox.not_sent(client_id, failure, self.now_ms),
        };
        deliver(delivery)
    }

    /// Goes on from the world of the session before, with what the server does not know.
    pub(crate) fn follow(&mut self, before: Self) -> Vec<Need> {
        if before.me.id != self.me.id {
            return Vec::new();
        }
        self.outbox = before.outbox;
        self.instance.follow(before.instance);
        self.whispers = before.whispers;
        self.unread.follow(&before.unread);
        let mut needs: Vec<_> = self
            .outbox
            .again()
            .into_iter()
            .flat_map(|delivery| deliver(Some(delivery)))
            .chain(self.unread.untold().map(Need::Say))
            .collect();

        self.histories = before.histories;
        if let Some(id) = self.histories.keep_latest() {
            if self.kind(id).is_some() {
                needs.extend(self.look(id, Window::Newest));
                if before.kept.was_looked_at(id) {
                    needs.extend(self.look_at_kept(id));
                }
            } else {
                self.histories.forget(id);
            }
        }
        needs
    }

    /// Everybody who is writing there now, whoever began first comes first.
    pub fn typists(&self, id: ConversationId) -> impl Iterator<Item = &Typist> {
        let typists = self.typing.of(id).iter();
        typists.filter(|typist| typist.until_ms > self.now_ms)
    }

    /// Whether [`World::read`] would change nothing.
    #[must_use]
    pub fn is_read(&self, id: ConversationId) -> bool {
        let Some(history) = self.histories.get(id).filter(|it| it.is_present()) else {
            return true;
        };
        let newest = history.messages().last().map(|it| it.id);
        newest.is_none() || (newest <= self.unread.read_until(id) && !self.unread.is_unread(id))
    }

    /// Marks everything as read that is loaded, if that is all there is. Returns what to
    /// tell the server, if there is something new to tell.
    pub fn read(&mut self, id: ConversationId) -> Option<ClientEvent> {
        if self.is_read(id) {
            return None;
        }
        let message_id = self.histories.get(id)?.messages().last()?.id;
        self.unread.read_everything(id, message_id);
        Some(self.unread.tell_read(id, message_id))
    }

    /// Marks everything up to a message as read, which does not have to be loaded. Returns what
    /// to tell the server, if there is something new to tell.
    pub fn read_until(&mut self, id: ConversationId, message: MessageId) -> Option<ClientEvent> {
        if self.unread.read_until(id) >= Some(message) {
            return None;
        }
        self.unread.read(id, message);
        Some(self.unread.tell_read(id, message))
    }

    /// Answers a message without opening its conversation, which says that it was read.
    pub fn answer(
        &mut self,
        id: ConversationId,
        message: MessageId,
        text: &str,
        now_ms: i64,
    ) -> Vec<Need> {
        let text = text.trim();
        let Some(kind) = self.kind(id).filter(|_| !text.is_empty()) else {
            return Vec::new();
        };
        let mut needs = self.send(Outgoing::new((kind, id), text.to_owned(), None, now_ms));
        needs.extend(self.read_until(id, message).map(Need::Say));
        needs
    }

    /// Marks a message and everything after it as not read. Returns what to tell the server.
    pub fn mark_unread_from(&mut self, id: ConversationId, message: MessageId) -> ClientEvent {
        let messages = self.histories.get(id).map_or(&[][..], |it| it.messages());
        let before = messages.iter().rev().find(|it| it.id < message);
        let before = before.map(|it| it.id);
        self.mark_unread(id, before)
    }

    /// Marks everything after a message as not read, or everything there is. Returns what to
    /// tell the server.
    pub fn mark_unread(&mut self, id: ConversationId, before: Option<MessageId>) -> ClientEvent {
        let message_id = before.unwrap_or_else(|| MessageId::new(0));
        self.unread.mark(id, message_id);
        self.unread.tell_unread(id, message_id)
    }
}
