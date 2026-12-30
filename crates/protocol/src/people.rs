//! What people ask about each other: finding somebody, being friends, and what two have in
//! common.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, SpaceId, UserId};

use crate::{RequestStatus, Status, User};

/// `GET /social/discover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct People {
    /// The page.
    pub users: Vec<Stranger>,
    /// How many there are on all pages.
    pub total: u32,
}

/// Somebody who can be found, and what connects them with whoever looks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Stranger {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub avatar_color: Option<String>,
    pub bio: Option<String>,
    pub status: Status,
    pub custom_status: Option<String>,
    pub created_at: i64,
    pub is_bot: bool,
    pub mutual_friend_count: usize,
    pub mutual_space_count: usize,
    pub relationship: Relationship,
    /// The request between the two that waits for an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<ItemId>,
}

/// What two people are to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Relationship {
    None,
    Friends,
    OutboundPending,
    InboundPending,
}

/// `GET /users/{id}/mutuals`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Mutuals {
    pub mutual_friends: Vec<User>,
    pub mutual_spaces: Vec<MutualSpace>,
}

/// A space both are in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct MutualSpace {
    pub id: SpaceId,
    pub name: String,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
}

/// `POST /social/requests`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskFriend {
    /// The name the other one signs in with.
    #[serde(default)]
    pub username: String,
}

/// A request to be friends that was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskedFriend {
    /// Always.
    pub success: bool,
    /// Which one it is.
    pub request_id: ItemId,
}

/// `PATCH /social/requests/:id`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AnswerFriend {
    /// What the other one says.
    pub status: RequestStatus,
}
