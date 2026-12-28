//! How far somebody read.

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::ServerEvent;
use veyvox_store::Write;

use crate::{App, Result, clock, hub::Audience};

/// What a client sends to mark everything as unread.
const NOTHING_READ: MessageId = MessageId::new(0);

impl App {
    /// Somebody read everything up to a message. Never goes back, because an old window
    /// can say so late. In a conversation they are not in, nothing happens.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub async fn acknowledge(
        &self,
        user_id: UserId,
        channel_id: ConversationId,
        message_id: MessageId,
    ) -> Result<()> {
        if self.conversation_of(user_id, channel_id).is_none() {
            return Ok(());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                write
                    .prepare_cached(
                        "INSERT INTO read_states (user_id, conversation_id, last_read_message_id, updated_at) \
                         VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO UPDATE \
                         SET last_read_message_id = excluded.last_read_message_id, updated_at = excluded.updated_at \
                         WHERE excluded.last_read_message_id > last_read_message_id",
                    )?
                    .execute((user_id, channel_id, message_id, clock::now()))?;

                let event = ServerEvent::ChannelAck {
                    channel_id,
                    message_id,
                };
                app.announce(write, Audience::User(user_id), event);
                app.announce_unread(write, user_id, channel_id)
            })
            .await
    }

    /// Makes what comes after a message unread again, or everything after no message.
    /// In a conversation they are not in, nothing happens.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub async fn mark_unread(
        &self,
        user_id: UserId,
        channel_id: ConversationId,
        message_id: MessageId,
    ) -> Result<()> {
        if self.conversation_of(user_id, channel_id).is_none() {
            return Ok(());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                if message_id == NOTHING_READ {
                    write.execute(
                        "DELETE FROM read_states WHERE user_id = ?1 AND conversation_id = ?2",
                        (user_id, channel_id),
                    )?;
                } else {
                    write.execute(
                        "INSERT OR REPLACE INTO read_states \
                         (user_id, conversation_id, last_read_message_id, updated_at) VALUES (?1, ?2, ?3, ?4)",
                        (user_id, channel_id, message_id, clock::now()),
                    )?;
                }

                let event = ServerEvent::MarkUnread {
                    channel_id,
                    message_id,
                };
                app.announce(write, Audience::User(user_id), event);
                app.announce_unread(write, user_id, channel_id)
            })
            .await
    }

    /// Tells somebody how much is unread now. Counted in the write, so that it fits
    /// between the messages the client hears of before and after.
    fn announce_unread(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        channel_id: ConversationId,
    ) -> Result<()> {
        let counts = self.read_unread(write, user_id, [channel_id])?;
        self.announce(write, Audience::User(user_id), counts);
        Ok(())
    }
}
