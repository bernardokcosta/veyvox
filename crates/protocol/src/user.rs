use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, MessageId, UserId};

use crate::ErrorBody;

/// How somebody appears to others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// There and reachable.
    Online,
    /// Away for a while.
    Idle,
    /// There, but not to be disturbed.
    Dnd,
    /// Not connected.
    #[default]
    Offline,
}

/// An account as others see it, or as its owner does ([`User::own`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(concrete(Id = UserId)))]
#[serde(rename_all = "camelCase")]
pub struct User<Id = UserId> {
    /// Its id.
    pub id: Id,
    /// The name it signs in with.
    pub username: String,
    /// The name it shows.
    pub display_name: Option<String>,
    /// URL of its picture.
    pub avatar: Option<String>,
    /// URL of the picture behind its profile.
    pub banner: Option<String>,
    /// Colour of its profile.
    pub accent_color: Option<String>,
    /// Colour shown instead of a picture.
    #[cfg_attr(feature = "typescript", ts(type = "AvatarColor | null"))]
    pub avatar_color: Option<String>,
    /// What it says about itself.
    pub bio: Option<String>,
    /// Whether it is there.
    pub status: Status,
    /// What it wrote next to its status.
    pub custom_status: Option<String>,
    /// Whether it manages the instance.
    pub is_admin: bool,
    /// Only the id is left of a deleted account.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub is_deleted: bool,
    /// Whether a program uses it.
    pub is_bot: bool,
    /// Whether it can be found by people who share nothing with it.
    pub discoverable: bool,
    /// When its profile last changed.
    pub profile_updated_at: i64,
    /// When it was created.
    pub created_at: i64,
    /// What only its owner is told.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(skip))]
    pub own: Option<OwnSettings>,
}

impl<Id> User<Id> {
    /// The name it shows: its display name, or the one it signs in with.
    #[must_use]
    pub fn shown_name(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.username)
    }
}

/// Settings of an account that only its owner sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OwnSettings {
    /// Whether others see what it is doing.
    pub show_activity: bool,
    /// Whether ids and similar are offered for copying.
    pub developer_mode: bool,
}

/// `POST /auth/register`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    /// The wanted name.
    #[serde(default)]
    pub username: String,
    /// The wanted password.
    #[serde(default)]
    pub password: String,
    /// The name to show.
    pub display_name: Option<String>,
    /// A colour of the palette; a random one otherwise.
    pub avatar_color: Option<String>,
    /// Needed while registration is closed.
    pub invite_token: Option<String>,
}

/// `POST /auth/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    /// The name.
    #[serde(default)]
    pub username: String,
    /// The password.
    #[serde(default)]
    pub password: String,
}

/// A session and whose it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    /// Goes into `Authorization: Bearer`.
    pub token: String,
    /// The account, as its owner sees it.
    pub user: User,
}

/// Whether a name can be signed up with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NameAnswer {
    /// Whether it can.
    pub available: bool,
    /// Why not, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Why not.
    #[serde(flatten)]
    pub error: Option<ErrorBody>,
}

/// Whether an invite to sign up works. A wrong one and one that was taken back look the
/// same, so that nobody can find out which there were.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteAnswer {
    /// Whether it does.
    pub valid: bool,
    /// Its name, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Why not, if it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<BadInvite>,
}

/// Why an invite does not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BadInvite {
    /// Its time is over.
    Expired,
    /// It was used as often as allowed.
    Exhausted,
    /// There is none.
    Invalid,
}

/// Something somebody is doing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Activity {
    /// What kind of thing.
    #[serde(rename = "type")]
    pub kind: ActivityKind,
    /// What it is called.
    pub name: String,
    /// First line below the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub details: Option<String>,
    /// Second line below the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub state: Option<String>,
    /// Since when, until when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub timestamps: Option<ActivityTimestamps>,
    /// Where in a song or video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub playback: Option<ActivityPlayback>,
    /// Pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub assets: Option<ActivityAssets>,
    /// Where to see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub url: Option<String>,
}

impl Activity {
    /// One with nothing but a name.
    #[must_use]
    pub const fn new(kind: ActivityKind, name: String) -> Self {
        Self {
            kind,
            name,
            details: None,
            state: None,
            timestamps: None,
            playback: None,
            assets: None,
            url: None,
        }
    }
}

/// The kinds of [`Activity`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum ActivityKind {
    Custom,
    Playing,
    Listening,
    Watching,
    Streaming,
}

/// When an [`Activity`] began and ends, in milliseconds since 1970.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[expect(missing_docs, reason = "the names say it")]
pub struct ActivityTimestamps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub start: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub end: Option<i64>,
}

/// How far a song or video is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ActivityPlayback {
    pub position_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub duration_ms: Option<i64>,
}

/// Pictures of an [`Activity`] and what they show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ActivityAssets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub large_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub large_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub small_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub small_text: Option<String>,
}

/// How far somebody has read a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ReadState {
    /// Which conversation.
    pub channel_id: veyvox_domain::ids::ConversationId,
    /// The newest message they have seen.
    pub last_read_message_id: MessageId,
}

/// Somebody's friend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Friend {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub accent_color: Option<String>,
    #[cfg_attr(feature = "typescript", ts(type = "AvatarColor | null"))]
    pub avatar_color: Option<String>,
    pub bio: Option<String>,
    pub status: Status,
    pub custom_status: Option<String>,
    pub created_at: i64,
    pub added_at: i64,
    pub is_bot: bool,
}

impl Friend {
    /// An account that somebody made a friend at `added_at`.
    #[must_use]
    pub fn new(user: User, added_at: i64) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar: user.avatar,
            banner: user.banner,
            accent_color: user.accent_color,
            avatar_color: user.avatar_color,
            bio: user.bio,
            status: user.status,
            custom_status: user.custom_status,
            created_at: user.created_at,
            added_at,
            is_bot: user.is_bot,
        }
    }
}

/// Somebody asking somebody to be friends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct FriendRequest {
    pub id: ItemId,
    pub from_id: UserId,
    pub to_id: UserId,
    pub status: RequestStatus,
    pub created_at: i64,
    /// The other one of the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub user: Option<User>,
}

/// What became of a request to be friends or to join.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum RequestStatus {
    Pending,
    Accepted,
    Declined,
}
