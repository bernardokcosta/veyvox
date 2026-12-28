//! Messages somebody keeps for themselves. A bookmark is a copy, which outlives the
//! message.

mod save;
pub(crate) mod view;

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, ItemId, MessageId, SpaceId, UserId};
use veyvox_protocol::{AuthorId, ErrorCode, ServerEvent};
use veyvox_store::rusqlite::{OptionalExtension, params};

pub use save::Saved;

use crate::{App, Failure, Result, hub::Audience};

const DEFAULT_LIMIT: u32 = 30;
const MAX_LIMIT: u32 = 100;

/// Where a bookmarked message was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum BookmarkKind {
    Channel,
    Dm,
}

impl BookmarkKind {
    const fn stored(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Dm => "dm",
        }
    }
}

impl std::str::FromStr for BookmarkKind {
    type Err = Failure;

    fn from_str(kind: &str) -> Result<Self> {
        match kind {
            "channel" => Ok(Self::Channel),
            "dm" => Ok(Self::Dm),
            _ => Err(ErrorCode::ValidationFailed.into()),
        }
    }
}

/// A bookmark and what became of the message.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum FileState {
    Available,
    Gone,
}

/// A page of somebody's bookmarks, newest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkPage {
    /// The bookmarks.
    pub items: Vec<Bookmark>,
    /// What to send for the next page, if there is one.
    pub next_cursor: Option<String>,
}

/// Which page of somebody's bookmarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookmarkQuery {
    after: Option<(i64, ItemId)>,
    limit: u32,
}

impl BookmarkQuery {
    /// Reads the parameters of a request.
    ///
    /// # Errors
    ///
    /// Refuses a cursor that is none of ours, and a limit that is not from 1 to 100.
    pub fn parse(cursor: Option<&str>, limit: Option<&str>) -> Result<Self> {
        let after = cursor
            .map(|cursor| {
                let (created_at, id) = cursor.split_once(':')?;
                Some((created_at.parse().ok()?, id.parse().ok()?))
            })
            .map(|cursor| cursor.ok_or(ErrorCode::ValidationFailed))
            .transpose()?;
        let limit = match limit {
            Some(limit) => limit
                .parse()
                .ok()
                .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                .ok_or(ErrorCode::ValidationFailed)?,
            None => DEFAULT_LIMIT,
        };
        Ok(Self { after, limit })
    }
}

impl App {
    /// A page of somebody's bookmarks.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn bookmarks(&self, user_id: UserId, query: BookmarkQuery) -> Result<BookmarkPage> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let mut items = app.view_bookmarks(
                    connection,
                    user_id,
                    "?2 IS NULL OR (bookmark.created_at, bookmark.id) < (?2, ?3)",
                    params![
                        user_id,
                        query.after.map(|(created_at, _)| created_at),
                        query.after.map(|(_, id)| id),
                        query.limit + 1
                    ],
                    &|name| app.has_file(name),
                )?;

                let has_more = items.len() > query.limit as usize;
                items.truncate(query.limit as usize);
                let next_cursor = items
                    .last()
                    .filter(|_| has_more)
                    .map(|last| format!("{}:{}", last.created_at, last.id));
                Ok(BookmarkPage { items, next_cursor })
            })
            .await
    }

    /// Which messages of a conversation somebody bookmarked.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn bookmarked_messages(
        &self,
        user_id: UserId,
        kind: BookmarkKind,
        id: ConversationId,
    ) -> Result<Vec<MessageId>> {
        self.store
            .read(move |connection| {
                let ids = connection
                    .prepare_cached(
                        "SELECT message_id FROM message_bookmarks \
                         WHERE user_id = ?1 AND kind = ?2 AND channel_id = ?3 ORDER BY message_id",
                    )?
                    .query_map((user_id, kind.stored(), id), |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                Ok(ids)
            })
            .await
    }

    /// Deletes a bookmark. One that is not there is gone already.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be deleted.
    pub async fn delete_bookmark(
        &self,
        user_id: UserId,
        kind: BookmarkKind,
        message_id: MessageId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let bookmark: Option<(ItemId, ConversationId)> = write
                    .query_row(
                        "SELECT id, channel_id FROM message_bookmarks \
                         WHERE user_id = ?1 AND kind = ?2 AND message_id = ?3",
                        (user_id, kind.stored(), message_id),
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let Some((id, channel_id)) = bookmark else {
                    return Ok(());
                };

                let copies = write
                    .prepare(
                        "SELECT filename FROM bookmark_attachments WHERE bookmark_id = ?1 AND filename IS NOT NULL",
                    )?
                    .query_map([id], |row| row.get(0))?
                    .collect::<Result<Vec<String>, _>>()?;
                write.execute("DELETE FROM message_bookmarks WHERE id = ?1", [id])?;
                app.discard_files(write, copies)?;

                let event = ServerEvent::BookmarkRemoved {
                    kind: kind.stored(),
                    channel_id,
                    message_id,
                };
                app.announce(write, Audience::User(user_id), event);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Whether an uploaded file is still there.
    fn has_file(&self, name: &str) -> bool {
        self.files.path(name).is_some_and(|path| path.is_file())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::another_form(Some("5"), None)]
    #[case::no_numbers(Some("a:b"), None)]
    #[case::empty(Some(""), None)]
    #[case::no_limit(None, Some("0"))]
    #[case::too_many(None, Some("101"))]
    #[case::not_a_limit(None, Some("many"))]
    fn a_page_that_cannot_be_is_refused(#[case] cursor: Option<&str>, #[case] limit: Option<&str>) {
        assert!(BookmarkQuery::parse(cursor, limit).is_err());
    }

    #[test]
    fn a_page_starts_after_its_cursor_and_has_a_usual_length() {
        assert_eq!(
            BookmarkQuery::parse(Some("5:7"), None).unwrap(),
            BookmarkQuery {
                after: Some((5, ItemId::new(7))),
                limit: DEFAULT_LIMIT
            }
        );
    }
}
