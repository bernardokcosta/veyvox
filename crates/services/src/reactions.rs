//! Reactions to messages, in channels and direct conversations.

use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, Reaction, ServerEvent};
use veyvox_store::rusqlite::{Connection, OptionalExtension, params};

use crate::{App, Conversation, Refusal, Result, accounts::ProfileRow, clock};

/// The longest reaction, in UTF-16 units. A sticker is the longest: it is named by its
/// file.
const EMOJI_MAX: usize = 200;

impl App {
    /// Reacts to a message. Returns whether that is new.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found` who does not take part in the conversation,
    /// without the permission, and too many at once.
    pub async fn react(
        &self,
        user_id: UserId,
        message_id: MessageId,
        emoji: String,
    ) -> Result<bool> {
        check_emoji(&emoji)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let (id, conversation) = app.reactable(write, user_id, message_id)?;
                if let Conversation::Channel(..) = conversation {
                    app.channel_with(user_id, id, Permissions::ADD_REACTIONS)?;
                }
                if has_reacted(write, user_id, message_id, &emoji)? {
                    return Ok(false);
                }
                app.reactions.take(user_id)?;

                let user = ProfileRow::load(write, user_id)?;
                let reaction = Reaction {
                    id: app.ids.next(ItemId::new),
                    message_id,
                    user_id,
                    emoji,
                    created_at: clock::now(),
                    user: user.map(|user| user.view(&app.presence)),
                };
                write.execute(
                    "INSERT INTO reactions (id, message_id, user_id, emoji, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        reaction.id,
                        message_id,
                        user_id,
                        reaction.emoji,
                        reaction.created_at
                    ],
                )?;

                let event = ServerEvent::ReactionAdded {
                    message_id,
                    reaction,
                };
                app.announce(write, conversation.audience(id), event);
                Ok(true)
            })
            .await
    }

    /// Takes a reaction back. Returns whether there was one.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found` who does not take part in the conversation, and
    /// too many at once.
    pub async fn unreact(
        &self,
        user_id: UserId,
        message_id: MessageId,
        emoji: String,
    ) -> Result<bool> {
        check_emoji(&emoji)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let (id, conversation) = app.reactable(write, user_id, message_id)?;
                if !has_reacted(write, user_id, message_id, &emoji)? {
                    return Ok(false);
                }
                app.reactions.take(user_id)?;

                write.execute(
                    "DELETE FROM reactions WHERE message_id = ?1 AND user_id = ?2 AND emoji = ?3",
                    params![message_id, user_id, emoji],
                )?;
                let event = ServerEvent::ReactionRemoved {
                    message_id,
                    user_id,
                    emoji,
                };
                app.announce(write, conversation.audience(id), event);
                Ok(true)
            })
            .await
    }

    /// Where a message is, if somebody can react to it at all.
    fn reactable(
        &self,
        connection: &Connection,
        user_id: UserId,
        message_id: MessageId,
    ) -> Result<(ConversationId, Conversation)> {
        let id = connection
            .prepare_cached("SELECT conversation_id FROM messages WHERE id = ?1")?
            .query_row([message_id], |row| row.get(0))
            .optional()?
            .ok_or(ErrorCode::MessageNotFound)?;
        let conversation = self
            .conversation_of(user_id, id)
            .ok_or(ErrorCode::MessageNotFound)?;

        if let Conversation::Dm(dm) = &conversation
            && self.is_abandoned(dm, user_id)
        {
            return Err(ErrorCode::NotDmMember.into());
        }
        Ok((id, conversation))
    }
}

fn check_emoji(emoji: &str) -> Result<()> {
    if (1..=EMOJI_MAX).contains(&emoji.encode_utf16().count()) {
        return Ok(());
    }
    Err(Refusal::new(ErrorCode::ValidationFailed)
        .with("field", "emoji")
        .with("reason", format!("must be 1 to {EMOJI_MAX} characters"))
        .into())
}

fn has_reacted(
    connection: &Connection,
    user_id: UserId,
    message_id: MessageId,
    emoji: &str,
) -> Result<bool> {
    Ok(connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM reactions WHERE message_id = ?1 AND user_id = ?2 AND emoji = ?3)",
        )?
        .query_row(params![message_id, user_id, emoji], |row| row.get(0))?)
}
