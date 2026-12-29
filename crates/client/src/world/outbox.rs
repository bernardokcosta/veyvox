//! Messages on their way to the server. One leaves only when the server has it, or when
//! its writer gives up: a request can be repeated, because the server recognises it by
//! its `client_id`. See `docs/systems/api.md`, "Sending again".

use std::{collections::VecDeque, time::Duration};

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, ItemId, MessageId, UserId};
use veyvox_protocol::{AuthorId, Message};

use super::history::Shared;
use crate::api::{Failure, Kind};

/// A message is repeated without asking for this long. Later its writer may have said it
/// in another way.
const PATIENCE_MS: i64 = 15 * 60 * 1000;
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(15);

/// A file on its way to the server, or one that was. No two have the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UploadId(u64);

impl UploadId {
    /// One that nothing has yet, not even from another day.
    #[must_use]
    pub fn random() -> Self {
        Self(rand::random())
    }
}

/// A file that goes with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enclosed {
    /// How it gets there.
    pub upload: UploadId,
    /// What the server calls it, once it is there.
    pub item: Option<ItemId>,
}

/// A message that somebody wrote here.
#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    /// How the server recognises it when it is sent again.
    pub client_id: String,
    /// Where it goes.
    pub conversation: ConversationId,
    /// What that is.
    pub kind: Kind,
    /// Its text.
    pub content: String,
    /// Files that go with it.
    pub files: Vec<Enclosed>,
    /// The message it answers.
    pub reply_to: Option<Shared>,
    /// When it was written, in milliseconds since 1970.
    pub created_at: i64,
    /// How it is going.
    pub state: Sending,
    tries: u32,
}

/// How sending a message is going.
#[derive(Debug, Clone, PartialEq)]
pub enum Sending {
    /// Its files are not with the server yet.
    Uploading,
    /// Another one goes first.
    Waiting,
    /// The server was asked, or will be soon.
    Asked,
    /// It is not tried any more, unless its writer says so.
    Failed(Failure),
}

/// A message on its way, as it is written down for the next time the app is opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unsent {
    client_id: String,
    conversation: ConversationId,
    content: String,
    files: Vec<Enclosed>,
    reply_to: Option<Message>,
    created_at: i64,
}

impl Unsent {
    /// Where it goes.
    #[must_use]
    pub const fn place(&self) -> ConversationId {
        self.conversation
    }

    /// The files it needs.
    pub fn uploads(&self) -> impl Iterator<Item = UploadId> {
        self.files.iter().map(|file| file.upload)
    }
}

/// One message to send, after waiting that long.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    /// The message.
    pub message: Outgoing,
    /// How long to wait first.
    pub after: Duration,
}

/// Every message on its way, in the order it was written.
#[derive(Debug, Clone, Default)]
pub(super) struct Outbox(VecDeque<Outgoing>);

impl Outgoing {
    /// A message that was just written.
    #[must_use]
    pub fn new(
        (kind, conversation): (Kind, ConversationId),
        content: String,
        reply_to: Option<Shared>,
        now_ms: i64,
    ) -> Self {
        Self {
            client_id: format!("{:032x}", rand::random::<u128>()),
            conversation,
            kind,
            content,
            files: Vec::new(),
            reply_to,
            created_at: now_ms,
            state: Sending::Waiting,
            tries: 0,
        }
    }

    /// Goes with these files, which are still on their way or already there.
    #[must_use]
    pub fn with_files(mut self, files: Vec<Enclosed>) -> Self {
        self.files = files;
        self
    }

    /// What the server calls its files, if all of them are there.
    #[must_use]
    pub fn items(&self) -> Option<Vec<ItemId>> {
        self.files.iter().map(|file| file.item).collect()
    }

    /// What it is before anybody asks the server.
    fn at_rest(&self) -> Sending {
        if self.items().is_some() {
            Sending::Waiting
        } else {
            Sending::Uploading
        }
    }

    /// The id of the message it answers.
    #[must_use]
    pub fn reply_to_id(&self) -> Option<MessageId> {
        self.reply_to.as_ref().map(|message| message.id)
    }
}

impl Outbox {
    pub(super) fn of(&self, id: ConversationId) -> impl Iterator<Item = &Outgoing> {
        self.0.iter().filter(move |it| it.conversation == id)
    }

    pub(super) fn add(&mut self, mut message: Outgoing) -> Option<Delivery> {
        message.state = message.at_rest();
        let id = message.conversation;
        self.0.push_back(message);
        self.next(id)
    }

    /// The next message of a conversation, if none of it is with the server: they arrive
    /// in the order they were written. One that failed does not hold up the others.
    fn next(&mut self, id: ConversationId) -> Option<Delivery> {
        if self.of(id).any(|it| it.state == Sending::Asked) {
            return None;
        }
        let next = self
            .0
            .iter_mut()
            .find(|it| it.conversation == id && it.state == Sending::Waiting)?;
        next.state = Sending::Asked;
        Some(Delivery {
            message: next.clone(),
            after: Duration::ZERO,
        })
    }

    /// A file is with the server.
    pub(super) fn uploaded(&mut self, upload: UploadId, item: ItemId) -> Option<Delivery> {
        let message = self.0.iter_mut().find(|message| {
            let mut files = message.files.iter();
            files.any(|file| file.upload == upload)
        })?;
        for file in &mut message.files {
            if file.upload == upload {
                file.item = Some(item);
            }
        }
        if message.state == Sending::Uploading {
            message.state = message.at_rest();
        }
        let id = message.conversation;
        self.next(id)
    }

    /// What is worth writing down.
    pub(super) fn unsent(&self) -> Vec<Unsent> {
        let unsent = self.0.iter().map(|message| Unsent {
            client_id: message.client_id.clone(),
            conversation: message.conversation,
            content: message.content.clone(),
            files: message.files.clone(),
            reply_to: message.reply_to.as_deref().cloned(),
            created_at: message.created_at,
        });
        unsent.collect()
    }

    /// Goes on with what was written down. What is old is only sent if its writer says so.
    pub(super) fn go_on(&mut self, unsent: Unsent, kind: Kind, now_ms: i64) -> Option<Delivery> {
        if self.0.iter().any(|it| it.client_id == unsent.client_id) {
            return None;
        }
        let mut message = Outgoing {
            client_id: unsent.client_id,
            conversation: unsent.conversation,
            kind,
            content: unsent.content,
            files: unsent.files,
            reply_to: unsent.reply_to.map(Shared::from),
            created_at: unsent.created_at,
            state: Sending::Waiting,
            tries: 0,
        };
        message.state = message.at_rest();
        let is_old = now_ms - message.created_at >= PATIENCE_MS;
        if is_old && message.state == Sending::Waiting {
            message.state = Sending::Failed(Failure::Unreachable);
        }
        let id = message.conversation;
        self.0.push_back(message);
        self.next(id)
    }

    /// What was with the server when the session ended is sent again.
    pub(super) fn again(&mut self) -> Vec<Delivery> {
        let mut places = Vec::new();
        for message in &mut self.0 {
            if message.state == Sending::Asked {
                message.state = Sending::Waiting;
            }
            if !places.contains(&message.conversation) {
                places.push(message.conversation);
            }
        }
        places.into_iter().filter_map(|id| self.next(id)).collect()
    }

    /// The server has it.
    pub(super) fn sent(&mut self, client_id: &str) -> Option<Delivery> {
        let place = self.0.iter().position(|it| it.client_id == client_id)?;
        let message = self.0.remove(place)?;
        self.next(message.conversation)
    }

    /// The server does not have it, or it is not known whether it does.
    pub(super) fn not_sent(
        &mut self,
        client_id: &str,
        failure: Failure,
        now_ms: i64,
    ) -> Option<Delivery> {
        let message = self.0.iter_mut().find(|it| it.client_id == client_id)?;
        let wait = failure.worth_repeating();
        if let Some(wait) = wait
            && now_ms - message.created_at < PATIENCE_MS
        {
            let backoff = LAST_RETRY.min(FIRST_RETRY * 2_u32.pow(message.tries.min(4)));
            message.tries += 1;
            return Some(Delivery {
                message: message.clone(),
                after: wait.max(backoff),
            });
        }
        message.state = Sending::Failed(failure);
        let id = message.conversation;
        self.next(id)
    }

    /// Its writer wants it to be sent after all.
    pub(super) fn retry(&mut self, client_id: &str, now_ms: i64) -> Option<Delivery> {
        let message = self.0.iter_mut().find(|it| it.client_id == client_id)?;
        if !matches!(message.state, Sending::Failed(_)) {
            return None;
        }
        message.state = message.at_rest();
        message.tries = 0;
        message.created_at = now_ms;
        let id = message.conversation;
        self.next(id)
    }

    /// Its writer does not want it any more.
    pub(super) fn discard(&mut self, client_id: &str) -> Option<Delivery> {
        self.sent(client_id)
    }

    /// The server tells everybody about a message before it answers who sent it. Takes
    /// that one out, so that it is not there twice.
    pub(super) fn recognise(&mut self, message: &Message, me: UserId) -> Option<Delivery> {
        if message.user_id != AuthorId::Account(me) {
            return None;
        }
        let same = self.0.iter().find(|it| {
            it.conversation == message.place.channel_id
                && it.state == Sending::Asked
                && it.content.trim() == message.content.as_deref().unwrap_or_default()
                && it.reply_to_id() == message.reply_to_id
                && it.files.len() == message.attachments.len()
        })?;
        let client_id = same.client_id.clone();
        self.sent(&client_id)
    }

    pub(super) fn forget(&mut self, id: ConversationId) {
        self.0.retain(|it| it.conversation != id);
    }
}
