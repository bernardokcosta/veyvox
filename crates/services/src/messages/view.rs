//! Messages as clients get them, with author, files, previews, reactions and the
//! message they answer.

use std::collections::HashMap;

use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    mentions::{Mentions, RoleMention},
};
use veyvox_protocol::{
    Attachment, Author, AuthorId, Embed, Message, MessageKind, Place, Reaction, Status, User,
};
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row};

use crate::{Result, accounts::ProfileRow, presence::Presence};

/// A message as it is stored.
#[derive(Debug, Clone)]
#[expect(missing_docs, reason = "the names say it")]
pub struct MessageRow {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    /// `None` for a webhook.
    pub user_id: Option<UserId>,
    pub reply_to_id: Option<MessageId>,
    pub kind: MessageKind,
    pub content: Option<String>,
    pub edited_at: Option<i64>,
    pub created_at: i64,
}

impl MessageRow {
    /// The columns [`MessageRow::read`] reads, of the table `messages`.
    pub const COLUMNS: &'static str = "messages.id, messages.conversation_id, messages.user_id, \
        messages.reply_to_id, messages.type = 'system', messages.content, messages.edited_at, messages.created_at";

    /// Reads [`MessageRow::COLUMNS`] from the start of the row.
    ///
    /// # Errors
    ///
    /// Fails if the columns are others.
    pub fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            user_id: row.get(2)?,
            reply_to_id: row.get(3)?,
            kind: if row.get(4)? {
                MessageKind::System
            } else {
                MessageKind::User
            },
            content: row.get(5)?,
            edited_at: row.get(6)?,
            created_at: row.get(7)?,
        })
    }

    /// The message with this id.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn load(connection: &Connection, id: MessageId) -> Result<Option<Self>> {
        let message = connection
            .prepare_cached(&format!(
                "SELECT {} FROM messages WHERE id = ?1",
                Self::COLUMNS
            ))?
            .query_row([id], Self::read)
            .optional()?;
        Ok(message)
    }
}

/// What a webhook said, and as whom.
struct WebhookRow {
    webhook_id: ItemId,
    webhook_name: String,
    name: String,
    avatar: Option<String>,
    roles: Vec<RoleMention>,
    embeds: Vec<Embed>,
}

/// Turns stored messages into what clients get. Accounts are read once each.
pub struct MessageViews<'a> {
    connection: &'a Connection,
    presence: &'a Presence,
    is_dm: bool,
    users: HashMap<UserId, Option<User>>,
}

impl<'a> MessageViews<'a> {
    /// For the messages of one conversation.
    #[must_use]
    pub fn new(connection: &'a Connection, presence: &'a Presence, is_dm: bool) -> Self {
        Self {
            connection,
            presence,
            is_dm,
            users: HashMap::new(),
        }
    }

    /// All of them, in the same order.
    ///
    /// # Errors
    ///
    /// Fails if something of them cannot be read.
    pub fn all(&mut self, rows: Vec<MessageRow>) -> Result<Vec<Message>> {
        rows.into_iter().map(|row| self.one(row)).collect()
    }

    /// One, with the message it answers.
    ///
    /// # Errors
    ///
    /// Fails if something of it cannot be read.
    pub fn one(&mut self, row: MessageRow) -> Result<Message> {
        let answered = row
            .reply_to_id
            .map(|id| MessageRow::load(self.connection, id))
            .transpose()?
            .flatten();
        let answered = answered
            .filter(|answered| answered.conversation_id == row.conversation_id)
            .map(|answered| self.answered(answered).map(Box::new))
            .transpose()?;

        let (id, content) = (row.id, row.content.clone());
        let webhook = self.webhook(&row)?;
        let mentions = self.mentions(&row, webhook.as_ref());
        let supplied = webhook
            .as_ref()
            .map_or_default(|webhook| webhook.embeds.clone());
        let mut message = self.base(row, webhook)?;

        if let Some((everyone, roles)) = mentions {
            message.mention_everyone = Some(everyone);
            message.mention_role_ids = Some(roles);
        }
        message.content = content;
        message.embeds = supplied;
        message.embeds.extend(self.embeds(id)?);
        message.reactions = self.reactions(id)?;
        message.reply_to = Some(answered);
        Ok(message)
    }

    /// One without what surrounds it: the message it answers, previews of its links
    /// and reactions. Enough for a list of messages out of their place.
    ///
    /// # Errors
    ///
    /// Fails if something of it cannot be read.
    pub fn alone(&mut self, row: MessageRow) -> Result<Message> {
        let webhook = self.webhook(&row)?;
        let mentions = self.mentions(&row, webhook.as_ref());
        let cards = webhook
            .as_ref()
            .map_or_default(|webhook| webhook.embeds.clone());

        let mut message = self.base(row, webhook)?;
        if let Some((everyone, roles)) = mentions {
            message.mention_everyone = Some(everyone);
            message.mention_role_ids = Some(roles);
        }
        message.embeds = cards;
        Ok(message)
    }

    /// The message another one answers: enough to show a line of it.
    fn answered(&mut self, row: MessageRow) -> Result<Message> {
        let webhook = self.webhook(&row)?;
        let embeds = webhook
            .as_ref()
            .filter(|_| row.content.is_none())
            .map_or_default(|webhook| webhook.embeds.clone());

        let mut message = self.base(row, webhook)?;
        message.embeds = embeds;
        message.reply_to = Some(None);
        Ok(message)
    }

    fn base(&mut self, row: MessageRow, webhook: Option<WebhookRow>) -> Result<Message> {
        let attachments = self.attachments(row.id)?;
        let place = Place {
            channel_id: row.conversation_id,
            dm_channel_id: self.is_dm.then_some(row.conversation_id),
        };
        let (user_id, user, webhook) = match (row.user_id, webhook) {
            (Some(user_id), _) => {
                let user = self
                    .user(user_id)?
                    .ok_or_else(|| missing("the author of a message"))?;
                (
                    AuthorId::Account(user_id),
                    Author::Account(Box::new(user)),
                    None,
                )
            }
            (None, Some(webhook)) => {
                let user = webhook_user(&webhook, row.created_at);
                (
                    AuthorId::Webhook(user.id.clone()),
                    Author::Webhook(Box::new(user)),
                    Some(webhook),
                )
            }
            (None, None) => return Err(missing("the webhook of a message")),
        };

        Ok(Message {
            id: row.id,
            place,
            user_id,
            reply_to_id: row.reply_to_id,
            content: row.content,
            kind: row.kind,
            edited_at: row.edited_at,
            created_at: row.created_at,
            mention_everyone: None,
            mention_role_ids: None,
            webhook_id: webhook
                .as_ref()
                .map(|webhook| webhook.webhook_id.to_string()),
            webhook_name: webhook.map(|webhook| webhook.webhook_name),
            user,
            attachments,
            embeds: Vec::new(),
            reactions: Vec::new(),
            reply_to: None,
        })
    }

    /// Whom a message of a channel mentions together, as far as it was allowed to.
    fn mentions(
        &self,
        row: &MessageRow,
        webhook: Option<&WebhookRow>,
    ) -> Option<(bool, Vec<RoleMention>)> {
        if self.is_dm {
            return None;
        }
        if row.kind == MessageKind::System {
            return Some((false, Vec::new()));
        }
        if let Some(webhook) = webhook {
            return Some((false, webhook.roles.clone()));
        }

        let mentions = row.content.as_deref().map_or_default(Mentions::parse);
        Some((mentions.everyone, mentions.roles.into_iter().collect()))
    }

    /// An account, `None` if there is none.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn user(&mut self, user_id: UserId) -> Result<Option<User>> {
        if let Some(user) = self.users.get(&user_id) {
            return Ok(user.clone());
        }

        let user =
            ProfileRow::load(self.connection, user_id)?.map(|profile| profile.view(self.presence));
        self.users.insert(user_id, user.clone());
        Ok(user)
    }

    fn webhook(&self, row: &MessageRow) -> Result<Option<WebhookRow>> {
        if row.user_id.is_some() {
            return Ok(None);
        }

        let webhook = self
            .connection
            .prepare_cached(
                "SELECT webhook_id, webhook_name, name, avatar, mention_role_ids, embeds FROM webhook_messages \
                 WHERE message_id = ?1",
            )?
            .query_row([row.id], |row| {
                Ok(WebhookRow {
                    webhook_id: row.get(0)?,
                    webhook_name: row.get(1)?,
                    name: row.get(2)?,
                    avatar: row.get(3)?,
                    roles: parse_role_mentions(&row.get::<_, String>(4)?),
                    embeds: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or_default(),
                })
            })
            .optional()?;
        Ok(webhook)
    }

    fn attachments(&self, id: MessageId) -> Result<Vec<Attachment>> {
        attachments_of(self.connection, id)
    }

    /// The previews of its links.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub fn embeds(&self, id: MessageId) -> Result<Vec<Embed>> {
        let place = |id| {
            if self.is_dm {
                (None, Some(id))
            } else {
                (Some(id), None)
            }
        };
        let embeds = self
            .connection
            .prepare_cached(
                "SELECT id, url, embed_type, provider, title, description, image, embed_url, width, height, color, \
                        created_at FROM embeds WHERE message_id = ?1 ORDER BY id",
            )?
            .query_map([id], |row| {
                let (message_id, dm_message_id) = place(id);
                Ok(Embed {
                    id: row.get::<_, ItemId>(0)?.into(),
                    message_id,
                    dm_message_id,
                    url: row.get(1)?,
                    embed_type: row.get(2)?,
                    provider: row.get(3)?,
                    title: row.get(4)?,
                    description: row.get(5)?,
                    image: row.get(6)?,
                    embed_url: row.get(7)?,
                    width: row.get(8)?,
                    height: row.get(9)?,
                    color: row.get(10)?,
                    created_at: row.get(11)?,
                    card: serde_json::Map::new(),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(embeds)
    }

    fn reactions(&mut self, id: MessageId) -> Result<Vec<Reaction>> {
        let mut reactions = self
            .connection
            .prepare_cached("SELECT id, user_id, emoji, created_at FROM reactions WHERE message_id = ?1 ORDER BY id")?
            .query_map([id], |row| {
                Ok(Reaction {
                    id: row.get(0)?,
                    message_id: id,
                    user_id: row.get(1)?,
                    emoji: row.get(2)?,
                    created_at: row.get(3)?,
                    user: None,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        for reaction in &mut reactions {
            reaction.user = self.user(reaction.user_id)?;
        }
        Ok(reactions)
    }
}

/// The files of a message.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn attachments_of(connection: &Connection, id: MessageId) -> Result<Vec<Attachment>> {
    let attachments = connection
        .prepare_cached(&format!(
            "SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE message_id = ?1 ORDER BY id"
        ))?
        .query_map([id], read_attachment)?
        .collect::<Result<_, _>>()?;
    Ok(attachments)
}

/// The columns [`read_attachment`] reads.
pub const ATTACHMENT_COLUMNS: &str = "attachments.id, attachments.message_id, attachments.filename, \
    attachments.original_name, attachments.mimetype, attachments.size, attachments.thumbnail_filename, \
    attachments.width, attachments.height, attachments.duration, attachments.playable, attachments.created_at";

/// Reads [`ATTACHMENT_COLUMNS`] from the start of the row.
///
/// # Errors
///
/// Fails if the columns are others.
pub fn read_attachment(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: row.get(0)?,
        message_id: row.get(1)?,
        filename: row.get(2)?,
        original_name: row.get(3)?,
        mimetype: row.get(4)?,
        size: row.get(5)?,
        thumbnail_filename: row.get(6)?,
        width: row.get(7)?,
        height: row.get(8)?,
        duration: row.get(9)?,
        playable: row.get(10)?,
        created_at: row.get(11)?,
    })
}

/// The roles in a stored list of mentions.
pub(super) fn parse_role_mentions(stored: &str) -> Vec<RoleMention> {
    let stored: Vec<String> = serde_json::from_str(stored).unwrap_or_default();
    stored.iter().filter_map(|role| role.parse().ok()).collect()
}

/// A webhook in the place of an account.
fn webhook_user(webhook: &WebhookRow, created_at: i64) -> User<String> {
    User {
        id: format!("webhook:{}", webhook.webhook_id),
        username: "webhook".to_owned(),
        display_name: Some(webhook.name.clone()),
        avatar: webhook.avatar.clone(),
        banner: None,
        accent_color: None,
        avatar_color: None,
        bio: None,
        status: Status::Offline,
        custom_status: None,
        is_admin: false,
        is_deleted: false,
        is_bot: false,
        discoverable: false,
        profile_updated_at: 0,
        created_at,
        own: None,
    }
}

fn missing(what: &str) -> crate::Failure {
    crate::Failure::Broken(format!("{what} is not in the database"))
}
