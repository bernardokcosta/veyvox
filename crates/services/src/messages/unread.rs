//! How much somebody has not read.
//!
//! The server counts when a session starts, when somebody says how far they read, and
//! when a client asks. A client counts new messages itself.

use std::collections::{BTreeMap, HashMap};

use veyvox_domain::{
    ids::{ConversationId, MessageId, SpaceId, UserId},
    mentions::{Mentions, Reader},
    permissions::Permissions,
};
use veyvox_protocol::ServerEvent;
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::view::parse_role_mentions;
use crate::{App, Conversation, Result, facts::Space};

/// Counting stops here: nobody is shown more.
const MAX_COUNT: u32 = 100;
/// So many messages with an `@` are looked at.
const MAX_SCANNED: u32 = 500;

/// Unread messages and mentions by conversation.
#[derive(Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct UnreadCounts {
    pub messages: BTreeMap<ConversationId, u32>,
    /// Only of channels: in a direct conversation every message counts as one.
    pub mentions: BTreeMap<ConversationId, u32>,
}

/// Whether somebody with these permissions may know how much there is to read.
#[must_use]
pub fn can_count(permissions: Permissions) -> bool {
    permissions.allows(Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY)
}

/// Counts for one person.
pub struct Counter<'a> {
    connection: &'a Connection,
    user_id: UserId,
    counts: UnreadCounts,
    suppressions: HashMap<SpaceId, (bool, bool)>,
}

impl<'a> Counter<'a> {
    /// Starts with nothing counted.
    #[must_use]
    pub fn new(connection: &'a Connection, user_id: UserId) -> Self {
        Self {
            connection,
            user_id,
            counts: UnreadCounts::default(),
            suppressions: HashMap::new(),
        }
    }

    /// Counts a channel.
    ///
    /// # Errors
    ///
    /// Fails if the messages cannot be read.
    pub fn channel(&mut self, space: &Space, id: ConversationId) -> Result<()> {
        let read_until = self.read_until(id)?;
        let messages = self.connection.prepare_cached(
            "SELECT count(*) FROM (SELECT 1 FROM messages WHERE conversation_id = ?1 AND id > ?2 \
             AND user_id IS NOT ?3 AND type = 'user' LIMIT ?4)",
        )?;
        let messages = count(messages, (id, read_until, self.user_id, MAX_COUNT))?;
        let mentions = if messages == 0 {
            0
        } else {
            self.mentions(space, id, read_until)?
        };

        self.counts.messages.insert(id, messages);
        self.counts.mentions.insert(id, mentions);
        Ok(())
    }

    /// Counts a direct conversation.
    ///
    /// # Errors
    ///
    /// Fails if the messages cannot be read.
    pub fn dm(&mut self, id: ConversationId) -> Result<()> {
        let messages = self.connection.prepare_cached(
            "SELECT count(*) FROM (SELECT 1 FROM messages WHERE conversation_id = ?1 AND id > ?2 \
             AND user_id <> ?3 AND NOT EXISTS (SELECT 1 FROM dm_pin_notices WHERE message_id = messages.id) \
             LIMIT ?4)",
        )?;
        let messages = count(
            messages,
            (id, self.read_until(id)?, self.user_id, MAX_COUNT),
        )?;

        self.counts.messages.insert(id, messages);
        Ok(())
    }

    /// What was counted.
    #[must_use]
    pub fn finish(self) -> UnreadCounts {
        self.counts
    }

    fn mentions(
        &mut self,
        space: &Space,
        id: ConversationId,
        read_until: MessageId,
    ) -> Result<u32> {
        let (suppresses_everyone, suppresses_roles) = self.suppressions(space.id)?;
        let reader = Reader {
            user_id: self.user_id,
            roles: space.roles_of(self.user_id),
            is_owner: space.owner_id == self.user_id,
            suppresses_everyone,
            suppresses_roles,
        };

        let mut statement = self.connection.prepare_cached(
            "SELECT messages.content, messages.user_id IS NULL, webhook_messages.mention_role_ids \
             FROM messages LEFT JOIN webhook_messages ON webhook_messages.message_id = messages.id \
             WHERE messages.conversation_id = ?1 AND messages.id > ?2 AND instr(messages.content, '@') > 0 \
               AND messages.user_id IS NOT ?3 AND messages.type = 'user' \
             ORDER BY messages.id DESC LIMIT ?4",
        )?;
        let mut rows = statement.query((id, read_until, self.user_id, MAX_SCANNED))?;

        let mut found = 0;
        while let Some(row) = rows.next()? {
            let mut mentions = Mentions::parse(row.get_ref(0)?.as_str().unwrap_or_default());
            if row.get(1)? {
                // A webhook mentions only the roles it was allowed to when it wrote.
                mentions.everyone = false;
                mentions.roles =
                    parse_role_mentions(&row.get::<_, Option<String>>(2)?.unwrap_or_default())
                        .into_iter()
                        .collect();
            }

            found += u32::from(mentions.reach(&reader));
            if found == MAX_COUNT {
                break;
            }
        }
        Ok(found)
    }

    fn read_until(&self, id: ConversationId) -> Result<MessageId> {
        let read_until = self
            .connection
            .prepare_cached("SELECT last_read_message_id FROM read_states WHERE user_id = ?1 AND conversation_id = ?2")?
            .query_row((self.user_id, id), |row| row.get(0))
            .optional()?;
        Ok(read_until.unwrap_or(MessageId::new(0)))
    }

    /// Whether they do not want to be meant by `@everyone`, and by roles.
    fn suppressions(&mut self, space_id: SpaceId) -> Result<(bool, bool)> {
        if let Some(known) = self.suppressions.get(&space_id) {
            return Ok(*known);
        }

        let suppressions = self
            .connection
            .prepare_cached(
                "SELECT suppress_everyone, suppress_roles FROM notification_settings \
                 WHERE user_id = ?1 AND space_id = ?2 AND channel_id IS NULL",
            )?
            .query_row((self.user_id, space_id), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?
            .unwrap_or_default();
        self.suppressions.insert(space_id, suppressions);
        Ok(suppressions)
    }
}

fn count(
    mut statement: veyvox_store::rusqlite::CachedStatement<'_>,
    parameters: impl veyvox_store::rusqlite::Params,
) -> Result<u32> {
    Ok(statement.query_row(parameters, |row| row.get(0))?)
}

impl App {
    /// How much somebody has not read of these conversations. Of what they cannot
    /// read, nothing.
    ///
    /// # Errors
    ///
    /// Fails if the messages cannot be read.
    pub async fn count_unread(
        &self,
        user_id: UserId,
        ids: Vec<ConversationId>,
    ) -> Result<ServerEvent> {
        let app = self.clone();
        self.store
            .read(move |connection| app.read_unread(connection, user_id, ids))
            .await
    }

    /// The same, where the database is open already.
    ///
    /// # Errors
    ///
    /// Fails if the messages cannot be read.
    pub(crate) fn read_unread(
        &self,
        connection: &Connection,
        user_id: UserId,
        ids: impl IntoIterator<Item = ConversationId>,
    ) -> Result<ServerEvent> {
        let is_admin = self.facts.is_admin(user_id);
        let mut counter = Counter::new(connection, user_id);

        for id in ids {
            match self.facts.conversation(id) {
                Some(Conversation::Channel(space, _))
                    if can_count(space.permissions_in(id, user_id, is_admin)) =>
                {
                    counter.channel(&space, id)?;
                }
                Some(Conversation::Channel(..)) => {
                    counter.counts.messages.insert(id, 0);
                    counter.counts.mentions.insert(id, 0);
                }
                Some(Conversation::Dm(dm)) if dm.is_open_for(user_id) && !dm.is_deleted => {
                    counter.dm(id)?;
                }
                Some(Conversation::Dm(_)) | None => {}
            }
        }

        let counts = counter.finish();
        Ok(ServerEvent::ChannelUnreadCount {
            counts: counts.messages,
            mention_counts: (!counts.mentions.is_empty()).then_some(counts.mentions),
        })
    }
}
