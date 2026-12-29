//! What is asked of conversations outside of spaces, and of the messages in any of them.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};

use crate::{Message, Patch};

/// `POST /dm` and `POST /dm/:id/members`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithUser {
    /// Whom to talk to, or to add.
    pub user_id: Option<UserId>,
}

/// `POST /dm/group`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGroup {
    /// Whom to start it with.
    #[serde(default)]
    pub users: Vec<Invited>,
    /// The conversation of two it grew out of. Whoever is in there can be added
    /// without being a friend.
    #[serde(default)]
    pub from_dm_channel_id: Option<ConversationId>,
}

/// One of the people to start a group with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invited {
    /// Which account.
    pub id: UserId,
}

/// `PATCH /dm/:id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeGroup {
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub name: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub icon: Patch<String>,
}

/// What a group looks like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct GroupLook {
    pub id: ConversationId,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub metadata_updated_at: i64,
}

/// `POST /dm/:id/transfer`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TransferGroup {
    /// Whose the group is from now on.
    pub new_owner_id: Option<UserId>,
}

/// `POST /dm/space-invite`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteToSpace {
    /// Whom.
    #[serde(default)]
    pub target: Option<InviteTarget>,
    /// Where to.
    #[serde(default)]
    pub space_id: Option<SpaceId>,
    /// The code to join with.
    #[serde(default)]
    pub invite_code: Option<String>,
    /// The instance the space is on, which has to be this one.
    #[serde(default)]
    pub space_instance_origin: Option<String>,
}

/// Whom an invite is for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteTarget {
    /// Which account.
    #[serde(default)]
    pub user_id: Option<UserId>,
}

/// An invite that was sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SentInvite {
    pub dm_channel_id: ConversationId,
    pub message_id: MessageId,
    pub message: Message,
}

/// `PUT /users/@me/sidebar-dms`: the conversations that stay in the narrow strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarDms {
    /// In the order they are shown in.
    pub dm_channel_ids: Vec<ConversationId>,
}

/// `GET /channels/{id}/search` and its direct-message twin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundMessages {
    /// The messages, newest first.
    pub results: Vec<Message>,
    /// How many there are together.
    pub total_count: usize,
}

/// What a message can have in it, as a search asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Contained {
    File,
    Image,
    Link,
}

impl Contained {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::File, Self::Image, Self::Link];

    /// Its name on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Image => "image",
            Self::Link => "link",
        }
    }

    /// The one with this name. Nothing else is looked for.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}
