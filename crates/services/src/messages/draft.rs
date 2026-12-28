//! A message before it is one. The same in channels and direct conversations.

use std::collections::BTreeSet;

use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    mentions::Mentions,
};
use veyvox_protocol::{CreateMessage, ErrorCode, MessageKind};
use veyvox_store::{
    StoreError, Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{MAX_LENGTH, view::MessageRow};
use crate::{App, Refusal, Result, clock};

/// What somebody wants to send, with what can be checked without the database
/// already checked.
#[derive(Debug, Clone)]
pub struct Draft {
    content: Option<String>,
    attachments: BTreeSet<ItemId>,
    reply_to_id: Option<MessageId>,
    client_id: Option<String>,
    is_dm: bool,
}

impl Draft {
    /// Checks a request to send to a channel.
    ///
    /// # Errors
    ///
    /// Refuses with `message_empty`, `content_too_long` or `attachment_invalid`.
    pub fn new(request: CreateMessage) -> Result<Self> {
        Self::parse(request, false)
    }

    /// Checks a request to send to a direct conversation.
    ///
    /// # Errors
    ///
    /// Refuses with `content_required`, `content_too_long` or `attachment_invalid`.
    pub fn for_dm(request: CreateMessage) -> Result<Self> {
        Self::parse(request, true)
    }

    fn parse(request: CreateMessage, is_dm: bool) -> Result<Self> {
        let content = request.content.filter(|content| !content.trim().is_empty());
        if content.is_none() && request.attachments.is_empty() {
            return Err(if is_dm {
                ErrorCode::ContentRequired.into()
            } else {
                ErrorCode::MessageEmpty.into()
            });
        }

        let attachments = request
            .attachments
            .iter()
            .map(|id| id.parse().map_err(|_| ErrorCode::AttachmentInvalid))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            content: content.as_deref().map(check_text).transpose()?,
            attachments,
            reply_to_id: request.reply_to_id,
            client_id: request.client_id,
            is_dm,
        })
    }

    /// Whom it mentions.
    #[must_use]
    pub fn mentions(&self) -> Mentions {
        self.content.as_deref().map_or_default(Mentions::parse)
    }

    /// The name its sender gave it.
    #[must_use]
    pub fn client_id(&self) -> Option<&str> {
        self.client_id.as_deref()
    }

    /// Checks the message it answers and its files. In a direct conversation, what the
    /// server wrote can be answered too.
    ///
    /// # Errors
    ///
    /// Refuses with `reply_target_invalid`, `attachment_invalid` or
    /// `attachment_not_owned`.
    pub fn check(
        &self,
        connection: &Connection,
        user_id: UserId,
        id: ConversationId,
    ) -> Result<()> {
        if let Some(reply_to_id) = self.reply_to_id {
            let answered = MessageRow::load(connection, reply_to_id)?;
            if !answered.is_some_and(|message| {
                message.conversation_id == id && (self.is_dm || message.kind == MessageKind::User)
            }) {
                return Err(ErrorCode::ReplyTargetInvalid.into());
            }
        }

        for attachment in &self.attachments {
            let uploader = connection
                .prepare_cached(
                    "SELECT uploader_id FROM attachments WHERE id = ?1 AND message_id IS NULL",
                )?
                .query_row([attachment], |row| row.get::<_, Option<UserId>>(0))
                .optional()?
                .ok_or(ErrorCode::AttachmentInvalid)?;
            if uploader.is_some_and(|uploader| uploader != user_id) {
                return Err(ErrorCode::AttachmentNotOwned.into());
            }
        }
        Ok(())
    }

    /// Stores it as the message `message_id`.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn insert(
        self,
        write: &Write<'_>,
        user_id: UserId,
        id: ConversationId,
        message_id: MessageId,
    ) -> Result<MessageRow, StoreError> {
        let created_at = clock::now();
        write
            .prepare_cached(
                "INSERT INTO messages (id, conversation_id, user_id, reply_to_id, content, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![message_id, id, user_id, self.reply_to_id, self.content, created_at])?;

        for attachment in &self.attachments {
            write.execute(
                "UPDATE attachments SET message_id = ?2 WHERE id = ?1",
                (attachment, message_id),
            )?;
        }
        if let Some(client_id) = &self.client_id {
            write.execute(
                "INSERT INTO message_send_keys (user_id, client_id, conversation_id, message_id, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![user_id, client_id, id, message_id, created_at],
            )?;
        }

        Ok(MessageRow {
            id: message_id,
            conversation_id: id,
            user_id: Some(user_id),
            reply_to_id: self.reply_to_id,
            kind: MessageKind::User,
            content: self.content,
            edited_at: None,
            created_at,
        })
    }
}

/// The text of a message as it is stored.
///
/// # Errors
///
/// Refuses with `content_required` or `content_too_long`.
pub fn check_text(content: &str) -> Result<String> {
    if content.trim().is_empty() {
        return Err(ErrorCode::ContentRequired.into());
    }
    if content.encode_utf16().count() > MAX_LENGTH {
        return Err(Refusal::new(ErrorCode::ContentTooLong)
            .with("max", MAX_LENGTH)
            .into());
    }
    Ok(content.trim().to_owned())
}

/// The message an earlier copy of the same request sent, if there was one.
///
/// # Errors
///
/// Refuses with `validation_failed` a name that is malformed or was used in another
/// conversation.
pub fn sent_before(
    connection: &Connection,
    user_id: UserId,
    id: ConversationId,
    client_id: Option<&str>,
) -> Result<Option<MessageId>> {
    const LENGTH: std::ops::RangeInclusive<usize> = 8..=64;
    let Some(client_id) = client_id else {
        return Ok(None);
    };
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    if !LENGTH.contains(&client_id.len()) || !client_id.bytes().all(is_plain) {
        return Err(ErrorCode::ValidationFailed.into());
    }

    let sent: Option<(ConversationId, MessageId)> = connection
        .prepare_cached("SELECT conversation_id, message_id FROM message_send_keys WHERE user_id = ?1 AND client_id = ?2")?
        .query_row((user_id, client_id), |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    match sent {
        Some((conversation_id, _)) if conversation_id != id => {
            Err(ErrorCode::ValidationFailed.into())
        }
        sent => Ok(sent.map(|(_, message_id)| message_id)),
    }
}

/// How long the name of a request is remembered. A client gives up long before.
const SEND_KEY_LIFETIME_MS: i64 = 7 * 24 * 60 * 60 * 1000;

impl App {
    /// Forgets the names of requests nobody sends again.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be deleted.
    pub async fn forget_send_keys(&self) -> Result<()> {
        self.store
            .write(|write| {
                write.execute(
                    "DELETE FROM message_send_keys WHERE created_at < ?1",
                    [clock::now() - SEND_KEY_LIFETIME_MS],
                )?;
                Ok(())
            })
            .await
    }
}
