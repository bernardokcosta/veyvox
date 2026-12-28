//! Messages in the channels of a space.

use veyvox_domain::{
    ids::{ConversationId, MessageId, RoleId, UserId},
    mentions::{Mentions, RoleMention},
    permissions::Permissions,
};
use veyvox_protocol::{CreateMessage, ErrorCode, Message, MessageKind, ServerEvent};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{
    draft::{Draft, check_text},
    history::Page,
    stored::replace_text,
    view::{MessageRow, MessageViews},
};
use crate::{App, Failure, Refusal, Result, facts::Space, hub::Audience};

/// What came of sending a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    /// It is new.
    Now(Box<Message>),
    /// The same request had sent it already.
    Before(Box<Message>),
}

impl App {
    /// A page of a channel, oldest message first.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `missing_permission`.
    pub async fn channel_history(
        &self,
        user_id: UserId,
        id: ConversationId,
        page: Page,
    ) -> Result<Vec<Message>> {
        self.channel_with(
            user_id,
            id,
            Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY,
        )?;

        let app = self.clone();
        self.store
            .read(move |connection| {
                MessageViews::new(connection, &app.presence, false).all(page.load(connection, id)?)
            })
            .await
    }

    /// Sends a message to a channel.
    ///
    /// # Errors
    ///
    /// Refuses without the permission for it or for what it mentions, and if its text,
    /// its files or the message it answers are not all right.
    pub async fn send_message(
        &self,
        user_id: UserId,
        id: ConversationId,
        request: CreateMessage,
    ) -> Result<Sent> {
        let space = self.channel_with(user_id, id, Permissions::SEND_MESSAGES)?;
        let client_id = request.client_id.clone();
        let app = self.clone();
        if let Some(sent) = self
            .store
            .read(move |c| app.sent_already(c, user_id, id, client_id.as_deref(), false))
            .await?
        {
            return Ok(sent);
        }

        if !request.attachments.is_empty() {
            self.channel_with(user_id, id, Permissions::ATTACH_FILES)?;
        }
        let draft = Draft::new(request)?;
        let mentions = draft.mentions();
        let may_mention = self
            .channel_with(user_id, id, Permissions::MENTION_EVERYONE)
            .is_ok();

        let app = self.clone();
        let sent = self
            .store
            .write(move |write| {
                // Again, now that nobody else writes: two copies of a request can come at once.
                if let Some(sent) =
                    app.sent_already(write, user_id, id, draft.client_id(), false)?
                {
                    return Ok(sent);
                }
                if !may_mention {
                    check_mentions(write, &space, &mentions, &Mentions::default())?;
                }
                draft.check(write, user_id, id)?;
                app.messages.take(user_id)?;

                let message_id = app.ids.next(MessageId::new);
                let row = draft.insert(write, user_id, id, message_id)?;
                let message = MessageViews::new(write, &app.presence, false).one(row)?;

                app.announce(
                    write,
                    Audience::Channel(id),
                    ServerEvent::MessageCreated {
                        message: message.clone(),
                    },
                );
                Ok::<_, Failure>(Sent::Now(Box::new(message)))
            })
            .await?;

        if let Sent::Now(message) = &sent {
            self.push_message(message);
            self.resolve_embeds(id, message.id, message.content.as_deref());
        }
        Ok(sent)
    }

    /// Changes the text of somebody's own message, while they see its channel.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found`, `system_message_immutable`,
    /// `message_edit_not_author`, or if the new text is not all right.
    pub async fn edit_message(
        &self,
        user_id: UserId,
        id: MessageId,
        content: &str,
    ) -> Result<Message> {
        let content = check_text(content)?;

        let app = self.clone();
        let message = self
            .store
            .write(move |write| {
                let mut row = MessageRow::load(write, id)?.ok_or(ErrorCode::MessageNotFound)?;
                let space = app
                    .channel_with(user_id, row.conversation_id, Permissions::VIEW_CHANNEL)
                    .map_err(|_| ErrorCode::MessageNotFound)?;
                if row.kind == MessageKind::System {
                    return Err(ErrorCode::SystemMessageImmutable.into());
                }
                if row.user_id != Some(user_id) {
                    return Err(ErrorCode::MessageEditNotAuthor.into());
                }
                if app
                    .channel_with(user_id, row.conversation_id, Permissions::MENTION_EVERYONE)
                    .is_err()
                {
                    let before = row.content.as_deref().map_or_default(Mentions::parse);
                    check_mentions(write, &space, &Mentions::parse(&content), &before)?;
                }

                replace_text(write, &mut row, content)?;
                let channel_id = row.conversation_id;
                let message = MessageViews::new(write, &app.presence, false).one(row)?;
                let event = ServerEvent::MessageUpdated {
                    message: message.clone(),
                };
                app.announce(write, Audience::Channel(channel_id), event);
                Ok::<_, Failure>(message)
            })
            .await?;

        self.resolve_embeds(
            message.place.channel_id,
            message.id,
            message.content.as_deref(),
        );
        Ok(message)
    }

    /// Deletes somebody's own message, or anybody's with the permission.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found` or `message_delete_forbidden`.
    pub async fn delete_message(&self, user_id: UserId, id: MessageId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let row = MessageRow::load(write, id)?.ok_or(ErrorCode::MessageNotFound)?;
                let channel_id = row.conversation_id;
                app.channel_with(user_id, channel_id, Permissions::VIEW_CHANNEL)
                    .map_err(|_| ErrorCode::MessageNotFound)?;
                if row.user_id != Some(user_id)
                    && app
                        .channel_with(user_id, channel_id, Permissions::MANAGE_MESSAGES)
                        .is_err()
                {
                    return Err(ErrorCode::MessageDeleteForbidden.into());
                }

                app.remove_message(write, id)?;
                let event = ServerEvent::MessageDeleted {
                    message_id: id,
                    channel_id,
                };
                app.announce(write, Audience::Channel(channel_id), event);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// A message as clients get it.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found`.
    pub async fn load_message(&self, id: MessageId) -> Result<Message> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let row = MessageRow::load(connection, id)?.ok_or(ErrorCode::MessageNotFound)?;
                let is_dm = app.facts.dm(row.conversation_id).is_some();
                MessageViews::new(connection, &app.presence, is_dm).one(row)
            })
            .await
    }
}

/// Refuses mentions of many people by somebody without the permission, except of
/// roles that anybody may mention.
fn check_mentions(
    connection: &Connection,
    space: &Space,
    mentions: &Mentions,
    before: &Mentions,
) -> Result<()> {
    let owner_is_free = is_freely_mentioned(connection, space, RoleMention::Owner)?;
    let is_free = |role| match role {
        RoleMention::Owner => owner_is_free,
        RoleMention::Role(id) => is_mentionable(space, id),
    };

    if mentions.need_permission(before, is_free) {
        return Err(Refusal::missing(Permissions::MENTION_EVERYONE).into());
    }
    Ok(())
}

/// Whether anybody may mention these people together.
pub(crate) fn is_freely_mentioned(
    connection: &Connection,
    space: &Space,
    role: RoleMention,
) -> Result<bool> {
    let RoleMention::Role(id) = role else {
        let is_free = connection
            .prepare_cached("SELECT owner_mentionable FROM spaces WHERE id = ?1")?
            .query_row([space.id], |row| row.get(0))
            .optional()?;
        return Ok(is_free.unwrap_or_default());
    };
    Ok(is_mentionable(space, id))
}

fn is_mentionable(space: &Space, id: RoleId) -> bool {
    id != space.id.everyone_role() && space.roles.get(&id).is_some_and(|role| role.mentionable)
}
