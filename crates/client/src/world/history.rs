//! The messages of the conversations that were looked at. What is kept of one is a part
//! without gaps. See `docs/systems/message-list.md`.

use std::{collections::HashMap, ops::Deref, sync::Arc};

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{Embed, Message, Reaction};

/// How many messages the server gives at once.
pub const PAGE: usize = 50;
/// A message that arrives in a conversation with this many drops the oldest one.
const MAX_MESSAGES: usize = 200;
/// The conversation that was not looked at for longest is forgotten if there are more.
const MAX_CONVERSATIONS: usize = 20;

/// A message that several places hold. Two are the same if nothing changed in between, so
/// comparing them costs nothing.
#[derive(Debug, Clone)]
pub struct Shared(Arc<Message>);

impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Deref for Shared {
    type Target = Message;

    fn deref(&self) -> &Message {
        &self.0
    }
}

impl From<Message> for Shared {
    fn from(message: Message) -> Self {
        Self(Arc::new(message))
    }
}

/// A part of the history that can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Window {
    /// The newest messages.
    Newest,
    /// Those right before a message.
    Before(MessageId),
    /// Those right after a message.
    After(MessageId),
    /// A message with those before and after it.
    Around(MessageId),
}

/// How asking for the messages of a conversation went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Loading {
    /// Nobody asked, or it is done.
    #[default]
    Idle,
    /// The server was asked.
    Asked,
    /// It gave no answer.
    Failed,
}

/// The messages of one conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    /// Oldest first.
    messages: Vec<Shared>,
    has_older: bool,
    /// Whether the newest message there is comes last in `messages`.
    is_present: bool,
    /// What arrived while there was a gap before it.
    held: Vec<Shared>,
    asked: Vec<Window>,
    /// What changed since the server was asked: its answer can be older than that.
    meanwhile: Vec<Change>,
    loading: Loading,
    /// The larger, the later it was looked at.
    looked_at: u64,
}

/// Something that happened to messages that were sent before.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Change {
    Edited(Box<Message>),
    Deleted(MessageId),
    Embeds(MessageId, Vec<Embed>),
    Reacted(MessageId, Box<Reaction>),
    Unreacted(MessageId, UserId, String),
}

impl History {
    /// The messages that are loaded, oldest first.
    #[must_use]
    pub fn messages(&self) -> &[Shared] {
        &self.messages
    }

    /// One of them.
    #[must_use]
    pub fn message(&self, id: MessageId) -> Option<&Shared> {
        let place = self.messages.binary_search_by_key(&id, |it| it.id).ok()?;
        self.messages.get(place)
    }

    /// Whether there are messages before the first one.
    #[must_use]
    pub const fn has_older(&self) -> bool {
        self.has_older
    }

    /// Whether the last one is the newest there is.
    #[must_use]
    pub const fn is_present(&self) -> bool {
        self.is_present
    }

    /// How the first question went. Later ones do not take away what is there.
    #[must_use]
    pub const fn loading(&self) -> Loading {
        self.loading
    }

    /// Whether the server was asked for this and did not answer yet.
    #[must_use]
    pub fn is_asked(&self, window: Window) -> bool {
        self.asked.contains(&window)
    }

    /// Whether the server has to be asked for this.
    fn ask(&mut self, window: Window) -> bool {
        let is_useful = match window {
            Window::Newest | Window::Around(_) => true,
            Window::Before(id) => {
                self.has_older && self.messages.first().is_some_and(|it| it.id == id)
            }
            Window::After(id) => {
                !self.is_present && self.messages.last().is_some_and(|it| it.id == id)
            }
        };
        if !is_useful || self.is_asked(window) {
            return false;
        }
        if matches!(window, Window::Newest | Window::Around(_)) {
            // Whatever else was asked belongs to messages that go away.
            self.asked.clear();
        }
        self.asked.push(window);
        self.loading = Loading::Asked;
        true
    }

    /// Whether an answer to this is still wanted.
    fn expects(&mut self, window: Window) -> bool {
        let before = self.asked.len();
        self.asked.retain(|asked| *asked != window);
        before != self.asked.len()
    }

    fn answered(&mut self, window: Window, answer: Vec<Message>) {
        if !self.expects(window) {
            return;
        }
        let answer: Vec<_> = answer.into_iter().map(Shared::from).collect();
        let is_full = answer.len() >= PAGE;
        match window {
            Window::Newest => {
                self.messages = answer;
                self.has_older = is_full;
                self.is_present = true;
            }
            Window::Around(id) => {
                let before = answer.iter().filter(|it| it.id < id).count();
                let after = answer.iter().filter(|it| it.id > id).count();
                self.messages = answer;
                self.has_older = before >= PAGE / 2;
                self.is_present = after < PAGE / 2;
            }
            Window::Before(id) => {
                if self.messages.first().is_some_and(|it| it.id == id) {
                    self.messages.splice(0..0, answer);
                    self.has_older = is_full;
                }
            }
            Window::After(id) => {
                if self.messages.last().is_some_and(|it| it.id == id) {
                    self.messages.extend(answer);
                    self.is_present = !is_full;
                }
            }
        }
        if self.is_present {
            let newest = self.messages.last().map(|it| it.id);
            let held = std::mem::take(&mut self.held);
            self.messages
                .extend(held.into_iter().filter(|it| Some(it.id) > newest));
        }
        for change in self.meanwhile.clone() {
            self.make(&change);
        }
        self.settle(Loading::Idle);
    }

    fn not_answered(&mut self, window: Window) {
        if self.expects(window) {
            self.settle(Loading::Failed);
        }
    }

    fn settle(&mut self, loading: Loading) {
        if self.asked.is_empty() {
            self.meanwhile.clear();
            self.loading = loading;
        }
    }

    fn arrived(&mut self, message: Shared) {
        let is_loading = self
            .asked
            .iter()
            .any(|asked| !matches!(asked, Window::Before(_)));
        let list = if self.is_present {
            &mut self.messages
        } else {
            &mut self.held
        };
        // It can be the answer to a request before it arrives, and two that were sent at
        // once can arrive in either order.
        if let Err(place) = list.binary_search_by_key(&message.id, |it| it.id) {
            list.insert(place, message.clone());
        }
        if self.is_present && is_loading {
            self.held.push(message);
        }
        if self.held.len() > MAX_MESSAGES {
            self.held.remove(0);
        }
        if self.is_present && self.messages.len() > MAX_MESSAGES {
            self.messages.remove(0);
            self.has_older = true;
        }
    }

    fn change(&mut self, change: Change) {
        self.make(&change);
        if !self.asked.is_empty() {
            self.meanwhile.push(change);
        }
    }

    fn make(&mut self, change: &Change) {
        let id = match change {
            Change::Edited(message) => message.id,
            Change::Deleted(id)
            | Change::Embeds(id, _)
            | Change::Reacted(id, _)
            | Change::Unreacted(id, ..) => *id,
        };
        for list in [&mut self.messages, &mut self.held] {
            if let Change::Deleted(id) = *change {
                list.retain(|it| it.id != id);
                for message in list.iter_mut() {
                    if message.reply_to_id == Some(id) {
                        Arc::make_mut(&mut message.0).reply_to = Some(None);
                    }
                }
                continue;
            }
            if let Change::Edited(edited) = change {
                for answer in list.iter_mut().filter(|it| it.reply_to_id == Some(id)) {
                    if let Some(Some(quoted)) = &mut Arc::make_mut(&mut answer.0).reply_to {
                        quoted.content.clone_from(&edited.content);
                        quoted.edited_at = edited.edited_at;
                    }
                }
            }
            if let Ok(place) = list.binary_search_by_key(&id, |it| it.id)
                && let Some(message) = list.get_mut(place)
            {
                change.apply(Arc::make_mut(&mut message.0));
            }
        }
    }
}

impl Change {
    fn apply(&self, message: &mut Message) {
        match self {
            Self::Edited(edited) => {
                // Not everything about a message is told again when its text changes.
                message.content.clone_from(&edited.content);
                message.edited_at = edited.edited_at;
                message.embeds.clone_from(&edited.embeds);
                message.mention_everyone = edited.mention_everyone;
                message
                    .mention_role_ids
                    .clone_from(&edited.mention_role_ids);
            }
            Self::Embeds(_, embeds) => message.embeds.clone_from(embeds),
            Self::Reacted(_, reaction) => {
                let is_new = !message
                    .reactions
                    .iter()
                    .any(|it| it.user_id == reaction.user_id && it.emoji == reaction.emoji);
                if is_new {
                    message.reactions.push((**reaction).clone());
                }
            }
            Self::Unreacted(_, user_id, emoji) => message
                .reactions
                .retain(|it| it.user_id != *user_id || it.emoji != *emoji),
            Self::Deleted(_) => {}
        }
    }
}

/// The history of every conversation that was looked at lately.
#[derive(Debug, Clone, Default)]
pub(super) struct Histories {
    all: HashMap<ConversationId, History>,
    looks: u64,
}

impl Histories {
    pub(super) fn get(&self, id: ConversationId) -> Option<&History> {
        self.all.get(&id)
    }

    /// It is the one that was looked at last, if it is there.
    pub(super) fn come_to(&mut self, id: ConversationId) {
        self.looks += 1;
        if let Some(history) = self.all.get_mut(&id) {
            history.looked_at = self.looks;
        }
    }

    /// Whether the server has to be asked for this part of a conversation.
    pub(super) fn ask(&mut self, id: ConversationId, window: Window) -> bool {
        self.looks += 1;
        let history = self.all.entry(id).or_default();
        history.looked_at = self.looks;
        let has_to = history.ask(window);
        if self.all.len() > MAX_CONVERSATIONS {
            let oldest = self.all.iter().min_by_key(|(_, it)| it.looked_at);
            if let Some(id) = oldest.map(|(id, _)| *id) {
                self.all.remove(&id);
            }
        }
        has_to
    }

    /// The server answered, or did not.
    pub(super) fn answered(
        &mut self,
        id: ConversationId,
        window: Window,
        answer: Option<Vec<Message>>,
    ) {
        if let Some(history) = self.all.get_mut(&id) {
            match answer {
                Some(answer) => history.answered(window, answer),
                None => history.not_answered(window),
            }
        }
    }

    pub(super) fn arrived(&mut self, message: Shared) {
        if let Some(history) = self.all.get_mut(&message.place.channel_id) {
            history.arrived(message);
        }
    }

    pub(super) fn change(&mut self, id: ConversationId, change: Change) {
        if let Some(history) = self.all.get_mut(&id) {
            history.change(change);
        }
    }

    /// For what the server tells without saying where it happened. The ids of messages
    /// are different in all conversations.
    pub(super) fn change_anywhere(&mut self, change: &Change) {
        for history in self.all.values_mut() {
            history.change(change.clone());
        }
    }

    pub(super) fn forget(&mut self, id: ConversationId) {
        self.all.remove(&id);
    }

    /// Keeps only the conversation that was looked at last, to show it until the server
    /// said what was missed. The others are asked for when somebody looks at them.
    pub(super) fn keep_latest(&mut self) -> Option<ConversationId> {
        let latest = self.all.iter().max_by_key(|(_, it)| it.looked_at);
        let id = latest.map(|(id, _)| *id)?;
        self.all.retain(|other, _| *other == id);
        if let Some(history) = self.all.get_mut(&id) {
            history.asked.clear();
            history.held.clear();
            history.settle(Loading::Idle);
        }
        Some(id)
    }
}
