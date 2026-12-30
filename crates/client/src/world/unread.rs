//! What was not read yet. The server counts when a session starts; from then on the
//! client counts by the same rules. See `docs/systems/websocket.md`, "Unread messages".

use std::collections::{BTreeMap, HashMap};

use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{ClientEvent, ReadState};

/// Counting stops here: it means "this many or more".
pub const MAX_COUNT: u32 = 100;

/// How much of every conversation was read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unread(HashMap<ConversationId, Progress>);

/// How much of one conversation was read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Progress {
    is_unread: bool,
    read_until: Option<MessageId>,
    /// The newest message that can be unread and is in the counts: the same one can be in
    /// `ready` and arrive after it.
    counted_until: Option<MessageId>,
    /// `None` until the server counted.
    messages: Option<u32>,
    mentions: u32,
    /// What the server was told and did not confirm. A connection that breaks loses it.
    untold: Option<Told>,
}

/// What somebody did here that the server has to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// Read up to this message.
    Read(MessageId),
    /// Unread from after this message on; 0 for all.
    Unread(MessageId),
}

impl Told {
    const fn event(self, channel_id: ConversationId) -> ClientEvent {
        match self {
            Self::Read(message_id) => ClientEvent::ChannelAck {
                channel_id,
                message_id,
            },
            Self::Unread(message_id) => ClientEvent::MarkUnread {
                channel_id,
                message_id,
            },
        }
    }
}

impl Unread {
    /// Starts from what the server says.
    pub(super) fn new(
        read_states: &[ReadState],
        newest: impl Iterator<Item = (ConversationId, MessageId)>,
        counts: &BTreeMap<ConversationId, u32>,
        mentions: &BTreeMap<ConversationId, u32>,
    ) -> Self {
        let mut unread = Self::default();
        for state in read_states {
            unread.0.entry(state.channel_id).or_default().read_until =
                Some(state.last_read_message_id);
        }
        for (id, message) in newest {
            let progress = unread.0.entry(id).or_default();
            progress.counted_until = Some(message);
            progress.is_unread = Some(message) > progress.read_until;
        }
        for (id, count) in counts {
            unread.0.entry(*id).or_default().messages = Some(*count);
        }
        for (id, count) in mentions {
            unread.0.entry(*id).or_default().mentions = *count;
        }
        unread
    }

    /// Everything with something to read.
    pub(super) fn conversations(&self) -> impl Iterator<Item = ConversationId> {
        let unread = self.0.iter().filter(|(_, progress)| progress.is_unread);
        unread.map(|(id, _)| *id)
    }

    /// Whether there is something to read.
    #[must_use]
    pub fn is_unread(&self, id: ConversationId) -> bool {
        self.0.get(&id).is_some_and(|progress| progress.is_unread)
    }

    /// How many messages there are to read, up to [`MAX_COUNT`]. `None` if nobody
    /// counted yet.
    #[must_use]
    pub fn messages(&self, id: ConversationId) -> Option<u32> {
        self.0.get(&id)?.messages
    }

    /// How many of them mention the reader.
    #[must_use]
    pub fn mentions(&self, id: ConversationId) -> u32 {
        self.0.get(&id).map_or(0, |progress| progress.mentions)
    }

    /// The last message that was read.
    #[must_use]
    pub fn read_until(&self, id: ConversationId) -> Option<MessageId> {
        self.0.get(&id)?.read_until
    }

    /// Whether this message of the conversation is still to be read.
    #[must_use]
    pub(super) fn awaits(&self, id: ConversationId, message: MessageId) -> bool {
        self.is_unread(id) && Some(message) > self.read_until(id)
    }

    /// One more message that can be unread.
    pub(super) fn arrived(&mut self, id: ConversationId, message: MessageId, mentions: bool) {
        let progress = self.0.entry(id).or_default();
        if Some(message) <= progress.counted_until {
            return;
        }
        progress.is_unread = true;
        progress.counted_until = Some(message);
        progress.messages = Some(MAX_COUNT.min(progress.messages.unwrap_or(0) + 1));
        if mentions {
            progress.mentions = MAX_COUNT.min(progress.mentions + 1);
        }
    }

    /// What the server counted. Without `mentions` those stay as they are.
    pub(super) fn count(
        &mut self,
        counts: &BTreeMap<ConversationId, u32>,
        mentions: Option<&BTreeMap<ConversationId, u32>>,
    ) {
        for (id, count) in counts {
            let progress = self.0.entry(*id).or_default();
            progress.messages = Some(*count);
            progress.is_unread = *count > 0;
        }
        for (id, count) in mentions.into_iter().flatten() {
            self.0.entry(*id).or_default().mentions = *count;
        }
    }

    /// Read up to this message, which never goes back.
    pub(super) fn read(&mut self, id: ConversationId, message: MessageId) {
        let progress = self.0.entry(id).or_default();
        if let Some(Told::Read(told)) = progress.untold
            && told <= message
        {
            progress.untold = None;
        }
        progress.read_until = progress.read_until.max(Some(message));
        // What arrived in between is still to be read.
        progress.is_unread &= progress.counted_until > progress.read_until;
    }

    /// Read up to this message, and there is nothing after it: what was counted and is
    /// newer is gone.
    pub(super) fn read_everything(&mut self, id: ConversationId, message: MessageId) {
        self.read(id, message);
        self.0.entry(id).or_default().is_unread = false;
    }

    /// Unread from after this message on; 0 for all.
    pub(super) fn mark(&mut self, id: ConversationId, message: MessageId) {
        let progress = self.0.entry(id).or_default();
        progress.read_until = (message.get() != 0).then_some(message);
        progress.is_unread = true;
        progress.untold = None;
    }

    /// Notes that this person read up to this message, for the server.
    pub(super) fn tell_read(&mut self, id: ConversationId, message: MessageId) -> ClientEvent {
        self.tell(id, Told::Read(message))
    }

    /// Notes that this person marked it as unread, for the server.
    pub(super) fn tell_unread(&mut self, id: ConversationId, message: MessageId) -> ClientEvent {
        self.tell(id, Told::Unread(message))
    }

    fn tell(&mut self, id: ConversationId, told: Told) -> ClientEvent {
        self.0.entry(id).or_default().untold = Some(told);
        told.event(id)
    }

    /// What the server may not have heard, to say it again.
    pub(super) fn untold(&self) -> impl Iterator<Item = ClientEvent> {
        let all = self.0.iter();
        all.filter_map(|(id, progress)| Some(progress.untold?.event(*id)))
    }

    /// Goes on from the session before, with what the server may not have heard.
    pub(super) fn follow(&mut self, before: &Self) {
        for (id, progress) in &before.0 {
            let Some(told) = progress.untold else {
                continue;
            };
            match told {
                // Somebody read further on another device.
                Told::Read(message) if self.read_until(*id) >= Some(message) => continue,
                Told::Read(message) => self.read(*id, message),
                Told::Unread(message) => self.mark(*id, message),
            }
            self.tell(*id, told);
        }
    }

    pub(super) fn forget(&mut self, id: ConversationId) {
        self.0.remove(&id);
    }
}
