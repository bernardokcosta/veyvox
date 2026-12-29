use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    mentions::RoleMention,
};

use crate::{EmbedId, User};

/// How long the text of a message can be, in UTF-16 units: how browsers count.
pub const MAX_MESSAGE_LENGTH: usize = 4000;

/// Who wrote a message: a person, or the server telling what happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum MessageKind {
    #[default]
    User,
    System,
}

/// Where a message is. A direct message names its conversation twice, because its
/// readers were written at different times.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The conversation.
    pub channel_id: ConversationId,
    /// The conversation again, if it is a direct one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub dm_channel_id: Option<ConversationId>,
}

/// Who a message is from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Author {
    /// An account.
    Account(Box<User>),
    /// A webhook, which has a name and a picture but no account. Its id is
    /// `webhook:<id>`.
    Webhook(Box<User<String>>),
}

/// The id of an [`Author`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AuthorId {
    /// Of an account.
    Account(UserId),
    /// Of a webhook.
    Webhook(String),
}

/// A message with everything needed to show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// Its id.
    pub id: MessageId,
    /// Where it is.
    #[serde(flatten)]
    pub place: Place,
    /// Who it is from.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub user_id: AuthorId,
    /// The message it answers.
    pub reply_to_id: Option<MessageId>,
    /// Its text. JSON for a system message.
    pub content: Option<String>,
    /// Who wrote it.
    #[serde(rename = "type")]
    pub kind: MessageKind,
    /// When its text last changed.
    pub edited_at: Option<i64>,
    /// When it was sent.
    pub created_at: i64,
    /// Whether it mentions everyone, and was allowed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub mention_everyone: Option<bool>,
    /// The roles it mentions, and was allowed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub mention_role_ids: Option<Vec<RoleMention>>,
    /// The webhook that sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub webhook_id: Option<String>,
    /// The name of that webhook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub webhook_name: Option<String>,
    /// Its author.
    #[cfg_attr(feature = "typescript", ts(as = "User"))]
    pub user: Author,
    /// Its files.
    pub attachments: Vec<Attachment>,
    /// Previews of its links.
    pub embeds: Vec<Embed>,
    /// Who reacted with what.
    pub reactions: Vec<Reaction>,
    /// The message it answers.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::told"
    )]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub reply_to: Option<Option<Box<Self>>>,
}

/// One person's reaction with one emoji.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Reaction {
    pub id: ItemId,
    pub message_id: MessageId,
    pub user_id: UserId,
    pub emoji: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub user: Option<User>,
}

/// A file of a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Attachment {
    pub id: ItemId,
    pub message_id: Option<MessageId>,
    pub filename: String,
    pub original_name: String,
    pub mimetype: String,
    pub size: i64,
    pub thumbnail_filename: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration: Option<f64>,
    pub playable: Option<bool>,
    pub created_at: i64,
}

/// The preview of a link, or a card of a webhook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Embed {
    pub id: EmbedId,
    pub message_id: Option<MessageId>,
    pub dm_message_id: Option<MessageId>,
    pub url: String,
    #[cfg_attr(feature = "typescript", ts(type = "EmbedType"))]
    pub embed_type: String,
    #[cfg_attr(feature = "typescript", ts(type = "EmbedProvider | null"))]
    pub provider: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub embed_url: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub color: Option<String>,
    pub created_at: i64,
    /// What only a card of a webhook has.
    #[serde(flatten)]
    #[cfg_attr(feature = "typescript", ts(skip))]
    pub card: serde_json::Map<String, Value>,
}

/// `POST /channels/:id/messages` and its direct-message twin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMessage {
    /// The text.
    #[serde(default)]
    pub content: Option<String>,
    /// Files uploaded before.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// The message it answers.
    #[serde(default)]
    pub reply_to_id: Option<MessageId>,
    /// Chosen by the sender, so that sending again does not send twice.
    #[serde(default)]
    pub client_id: Option<String>,
}

/// A conversation between people, outside a space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct DmChannel {
    pub id: ConversationId,
    pub owner_id: Option<UserId>,
    pub created_at: i64,
    pub members: Vec<User>,
    pub last_message: Option<DmPreview>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub metadata_updated_at: i64,
}

/// The newest message of a direct conversation, for the list of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct DmPreview {
    pub id: MessageId,
    pub dm_channel_id: ConversationId,
    pub user_id: UserId,
    pub content: Option<String>,
    pub created_at: i64,
    #[serde(rename = "type")]
    pub kind: MessageKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub attachments: Vec<PreviewAttachment>,
}

/// A file in a [`DmPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct PreviewAttachment {
    /// Its media type.
    #[serde(rename = "type")]
    pub mimetype: String,
    /// The name it was uploaded with.
    pub filename: String,
}
