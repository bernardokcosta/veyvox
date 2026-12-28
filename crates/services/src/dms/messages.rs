//! Messages in direct conversations.

use std::sync::Arc;

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{CreateMessage, ErrorCode, Message, MessageKind, ServerEvent};
use veyvox_store::{Write, rusqlite::Connection};

use super::dm_of;
use crate::{
    App, Failure, Result,
    facts::Dm,
    hub::Audience,
    messages::{
        channel::Sent,
        draft::{Draft, check_text},
        history::Page,
        stored::replace_text,
        view::{MessageRow, MessageViews},
    },
};

impl App {
    /// The conversation, for somebody who is in it, closed or not.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`.
    pub fn dm_for(&self, user_id: UserId, id: ConversationId) -> Result<Arc<Dm>> {
        self.facts
            .dm(id)
            .filter(|dm| dm.is_member(user_id))
            .ok_or_else(|| ErrorCode::NotDmMember.into())
    }

    /// A page of a conversation, oldest message first.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`.
    pub async fn dm_history(
        &self,
        user_id: UserId,
        id: ConversationId,
        page: Page,
    ) -> Result<Vec<Message>> {
        self.dm_for(user_id, id)?;

        let app = self.clone();
        self.store
            .read(move |connection| {
                MessageViews::new(connection, &app.presence, true).all(page.load(connection, id)?)
            })
            .await
    }

    /// Sends a message to a conversation. Whoever had closed it has it back.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member` or `recipient_deleted`, and if its text, its files
    /// or the message it answers are not all right.
    pub async fn send_dm(
        &self,
        user_id: UserId,
        id: ConversationId,
        request: CreateMessage,
    ) -> Result<Sent> {
        self.dm_for(user_id, id)?;
        let client_id = request.client_id.clone();
        let draft = Draft::for_dm(request);

        let app = self.clone();
        let sent = self
            .store
            .write(move |write| {
                let dm = dm_of(write, id, user_id)?;
                if let Some(sent) =
                    app.sent_already(write, user_id, id, client_id.as_deref(), true)?
                {
                    return Ok(sent);
                }
                check_answerable(write, &dm, user_id)?;
                let draft = draft?;
                draft.check(write, user_id, id)?;
                app.messages.take(user_id)?;

                let row = draft.insert(write, user_id, id, app.ids.next(MessageId::new))?;
                let message = MessageViews::new(write, &app.presence, true).one(row)?;
                app.deliver(write, &dm, user_id, &message)?;
                Ok::<_, Failure>(Sent::Now(Box::new(message)))
            })
            .await?;

        if let Sent::Now(message) = &sent {
            self.push_message(message);
            self.resolve_embeds(id, message.id, message.content.as_deref());
        }
        Ok(sent)
    }

    /// Changes the text of somebody's own message.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found`, `not_dm_member`, `system_message_immutable`,
    /// `not_message_author` or `recipient_deleted`, or if the new text is not all right.
    pub async fn edit_dm_message(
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
                let (mut row, dm) = message_of(write, id, user_id)?;
                if row.kind == MessageKind::System {
                    return Err(ErrorCode::SystemMessageImmutable.into());
                }
                check_own(write, &row, &dm, user_id)?;

                replace_text(write, &mut row, content)?;
                let message = MessageViews::new(write, &app.presence, true).one(row)?;
                let event = ServerEvent::DmMessageUpdated {
                    message: message.clone(),
                };
                app.announce(write, Audience::Dm(dm.id), event);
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

    /// Deletes somebody's own message. Nobody can delete those of others here.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found`, `not_dm_member`, `not_message_author` or
    /// `recipient_deleted`.
    pub async fn delete_dm_message(&self, user_id: UserId, id: MessageId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let (row, dm) = message_of(write, id, user_id)?;
                check_own(write, &row, &dm, user_id)?;

                app.remove_message(write, id)?;
                let event = ServerEvent::DmMessageDeleted {
                    message_id: id,
                    dm_channel_id: dm.id,
                };
                app.announce(write, Audience::Dm(dm.id), event);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Shows a new message to everybody in a conversation. Its author has stopped
    /// typing, and whoever had closed it gets it back first.
    ///
    /// # Errors
    ///
    /// Fails if the conversation cannot be read or changed.
    pub(crate) fn deliver(
        &self,
        write: &mut Write<'_>,
        dm: &Dm,
        author: UserId,
        message: &Message,
    ) -> Result<()> {
        let others = dm.member_ids().filter(|user_id| *user_id != author);
        self.announce(
            write,
            Audience::Users(others.collect()),
            ServerEvent::DmTypingStop {
                dm_channel_id: dm.id,
                user_id: author,
            },
        );

        self.reopen(write, dm)?;
        self.announce(
            write,
            Audience::Users(dm.member_ids().collect()),
            ServerEvent::DmMessageCreated {
                message: message.clone(),
            },
        );
        Ok(())
    }

    /// Puts a conversation back on the list of whoever had closed it, because something
    /// happens in it.
    ///
    /// # Errors
    ///
    /// Fails if the conversation cannot be read or changed.
    pub(crate) fn reopen(&self, write: &mut Write<'_>, dm: &Dm) -> Result<()> {
        let closed = dm.members.iter().filter(|(_, is_closed)| *is_closed);
        let closed: Vec<_> = closed.map(|(user_id, _)| *user_id).collect();
        if closed.is_empty() {
            return Ok(());
        }

        write.execute(
            "UPDATE dm_members SET closed = 0 WHERE dm_channel_id = ?1 AND closed = 1",
            [dm.id],
        )?;
        self.facts.refresh_dm(write, dm.id)?;

        let dm_channel = self.view_dm(write, dm.id)?;
        self.announce(
            write,
            Audience::Users(closed),
            ServerEvent::DmChannelCreated { dm_channel },
        );
        Ok(())
    }
}

/// A message of a direct conversation, for somebody who is in it.
fn message_of(connection: &Connection, id: MessageId, user_id: UserId) -> Result<(MessageRow, Dm)> {
    let row = MessageRow::load(connection, id)?.ok_or(ErrorCode::MessageNotFound)?;
    let dm = Dm::load(connection, row.conversation_id)?.ok_or(ErrorCode::MessageNotFound)?;

    if dm.is_member(user_id) {
        Ok((row, dm))
    } else {
        Err(ErrorCode::NotDmMember.into())
    }
}

fn check_own(connection: &Connection, row: &MessageRow, dm: &Dm, user_id: UserId) -> Result<()> {
    if row.user_id != Some(user_id) {
        return Err(ErrorCode::NotMessageAuthor.into());
    }
    check_answerable(connection, dm, user_id)
}

/// Refuses a conversation of two whose other one deleted their account: it can only be
/// read.
fn check_answerable(connection: &Connection, dm: &Dm, user_id: UserId) -> Result<()> {
    if dm.owner_id.is_some() {
        return Ok(());
    }

    let others: Option<bool> = connection
        .prepare_cached(
            "SELECT min(is_deleted) FROM users JOIN dm_members ON user_id = users.id \
             WHERE dm_channel_id = ?1 AND user_id <> ?2",
        )?
        .query_row((dm.id, user_id), |row| row.get(0))?;
    if others == Some(true) {
        return Err(ErrorCode::RecipientDeleted.into());
    }
    Ok(())
}
