use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, ItemId, MessageId, RoleId, SpaceId, UserId},
    permissions::Permissions,
};

use crate::{RequestStatus, User};

/// Who can find and enter a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    /// Anybody.
    Public,
    /// Anybody can ask.
    Request,
    /// Only with an invite.
    #[default]
    Private,
}

/// How the owner appears among the members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OwnerDisplay {
    /// In a group of their own.
    pub hoisted: bool,
    /// The colour of their name.
    pub color: Option<String>,
    /// Whether that colour wins over the one of a role.
    pub color_overrides_roles: bool,
    /// With a crown.
    pub crown: bool,
    /// Whether the title can be mentioned.
    pub mentionable: bool,
}

/// A space without what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
    #[cfg_attr(feature = "typescript", ts(type = "AvatarColor | null"))]
    pub avatar_color: Option<String>,
    pub owner_id: UserId,
    pub owner_title: Option<String>,
    pub owner_display: OwnerDisplay,
    pub invite_code: Option<String>,
    pub visibility: Visibility,
    pub description: Option<String>,
    pub afk_channel_id: Option<ConversationId>,
    pub afk_timeout_seconds: i64,
    pub created_at: i64,
}

/// A space as one of its members sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FullSpace {
    /// The space.
    #[serde(flatten)]
    pub space: Space,
    /// The channels they can see.
    pub channels: Vec<Channel>,
    /// Every category.
    pub categories: Vec<Category>,
    /// Everybody in it.
    pub members: Vec<Member>,
    /// Every role, lowest first.
    pub roles: Vec<Role>,
    /// What they can do in the space.
    pub my_permissions: Permissions,
}

/// Somebody in a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Member {
    pub space_id: SpaceId,
    pub user_id: UserId,
    pub nickname: Option<String>,
    pub joined_at: i64,
    pub user: User,
    pub roles: Vec<Role>,
}

/// A role of a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Role {
    /// Its id.
    pub id: RoleId,
    /// Its space.
    pub space_id: SpaceId,
    /// Its name.
    pub name: String,
    /// The colour it gives.
    pub color: String,
    /// Higher ones outrank lower ones.
    pub position: i64,
    /// What it allows. Only for people who manage roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub permissions: Option<Permissions>,
    /// Whether everybody has it.
    pub is_everyone: bool,
    /// Whether anybody can mention it.
    pub mentionable: bool,
    /// Whether its members are listed apart.
    pub hoisted: bool,
    /// When it was created.
    pub created_at: i64,
    /// The bot it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub managed_bot_id: Option<UserId>,
}

/// Channels that belong together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Category {
    pub id: CategoryId,
    pub space_id: SpaceId,
    pub name: String,
    pub position: i64,
    pub is_private: bool,
    pub created_at: i64,
}

/// What a channel is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum ChannelKind {
    Text,
    Voice,
}

/// A channel of a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    /// Its id.
    pub id: ConversationId,
    /// Its space.
    pub space_id: SpaceId,
    /// Its name.
    pub name: String,
    /// What it is for.
    #[serde(rename = "type")]
    pub kind: ChannelKind,
    /// What it is about.
    pub topic: Option<String>,
    /// Its place among its neighbours.
    pub position: i64,
    /// Its category.
    pub category_id: Option<CategoryId>,
    /// Whether somebody without a role cannot see it.
    pub is_private: bool,
    /// Audio quality of a voice channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub voice_bitrate_kbps: Option<i64>,
    /// When it was created.
    pub created_at: i64,
    /// The newest message a person wrote in it. Left out where it is not looked up.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::told"
    )]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub last_message_id: Option<Option<MessageId>>,
    /// What the reader can do in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub my_permissions: Option<Permissions>,
}

/// Spaces that somebody put together in their sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SpaceFolder {
    pub id: ItemId,
    pub user_id: UserId,
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: i64,
    pub space_ids: Vec<SpaceId>,
}

/// The order of the sidebar: `{"t":"s","id":…}` for a space, `"f"` for a folder.
/// Written by the client and given back as it is.
pub type SpaceLayout = Vec<Value>;

/// Somebody asking to join a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct JoinRequest {
    pub id: ItemId,
    pub space_id: SpaceId,
    pub user_id: UserId,
    pub message: Option<String>,
    pub status: RequestStatus,
    pub decided_by: Option<UserId>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub user: Option<User>,
}

/// What somebody wants to be told about a space or one of its channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NotificationSetting {
    /// The space.
    pub space_id: SpaceId,
    /// The channel, or the whole space.
    pub channel_id: Option<ConversationId>,
    /// About what. `None` leaves it to the space, or to the default.
    pub level: Option<NotificationLevel>,
    /// Whether nothing at all.
    pub muted: bool,
    /// Until when.
    pub muted_until: Option<i64>,
    /// Whether `@everyone` does not count as a mention. Only for a space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub suppress_everyone: Option<bool>,
    /// Whether mentions of a role do not count. Only for a space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub suppress_roles: Option<bool>,
    /// When it last changed.
    pub updated_at: i64,
}

/// What to be told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum NotificationLevel {
    /// Every message.
    All,
    /// Mentions.
    #[default]
    Mentions,
    /// Nothing.
    Nothing,
}
