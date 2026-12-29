//! Messages that somebody keeps: pinned for everybody in a conversation, or bookmarked for
//! themselves.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, ItemId, MessageId, SpaceId, UserId};

use crate::{AuthorId, Message};

/// That a message is pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Pin {
    pub id: ItemId,
    /// The channel or the direct conversation.
    pub channel_id: ConversationId,
    pub message_id: MessageId,
    pub pinned_by_id: Option<UserId>,
    pub created_at: i64,
}

/// A pin with its message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinnedMessage {
    /// The pin.
    #[serde(flatten)]
    pub pin: Pin,
    /// The message, without what surrounds it.
    pub message: Message,
}

/// What is pinned in a conversation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pins {
    /// Oldest pin first.
    pub pins: Vec<PinnedMessage>,
    /// Until when the reader saw them.
    pub seen_at: Option<i64>,
}

/// Where a bookmarked message was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum BookmarkKind {
    Channel,
    Dm,
}

impl BookmarkKind {
    /// Its name on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Dm => "dm",
        }
    }

    /// The kind with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [Self::Channel, Self::Dm]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// A bookmark and what became of the message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Bookmark {
    pub id: ItemId,
    pub kind: BookmarkKind,
    pub message_id: MessageId,
    pub channel_id: ConversationId,
    pub space_id: Option<SpaceId>,
    pub content: Option<String>,
    pub author_id: AuthorId,
    pub author_name: String,
    pub space_name: Option<String>,
    pub channel_name: Option<String>,
    pub message_created_at: i64,
    pub created_at: i64,
    pub attachments: Vec<BookmarkedFile>,
    pub status: BookmarkStatus,
}

/// What became of a bookmarked message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookmarkStatus {
    /// It is as it was.
    Ok,
    /// It has another text.
    Edited,
    /// It is gone.
    Deleted,
    /// The reader cannot read it any more, and is told no more than that.
    Unavailable,
}

/// A file of a bookmarked message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct BookmarkedFile {
    pub id: ItemId,
    pub original_name: String,
    pub mimetype: String,
    pub size: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration: Option<f64>,
    pub playable: Option<bool>,
    pub state: FileState,
    pub filename: Option<String>,
    pub thumbnail_filename: Option<String>,
}

/// Whether a file can still be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum FileState {
    Available,
    Gone,
}

/// A page of somebody's bookmarks, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkPage {
    /// The bookmarks.
    pub items: Vec<Bookmark>,
    /// What to send for the next page, if there is one.
    pub next_cursor: Option<String>,
}
