//! Bookmarks as their owner gets them, with what became of each message.

use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{AuthorId, Embed};
use veyvox_store::rusqlite::{self, Connection, Params, Row};

use super::{Bookmark, BookmarkKind, BookmarkStatus, BookmarkedFile, FileState};
use crate::{App, Conversation, Result};

/// The message as it is now.
struct Original {
    channel_id: ConversationId,
    content: Option<String>,
}

impl App {
    /// The bookmarks of the user, who is parameter 1, that fulfil `condition`, newest
    /// first and as many as the last parameter says. `has_file` knows which files
    /// exist.
    pub(super) fn view_bookmarks(
        &self,
        connection: &Connection,
        user_id: UserId,
        condition: &str,
        parameters: impl Params,
        has_file: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<Bookmark>> {
        let mut statement = connection.prepare_cached(&format!(
            "SELECT bookmark.id, bookmark.kind, bookmark.message_id, bookmark.channel_id, bookmark.space_id, \
                    bookmark.content, bookmark.author_id, bookmark.author_name, bookmark.space_name, \
                    bookmark.channel_name, bookmark.message_created_at, bookmark.created_at, \
                    EXISTS (SELECT 1 FROM users WHERE id = bookmark.author_id), \
                    messages.conversation_id, messages.content, webhook_messages.embeds \
             FROM message_bookmarks AS bookmark LEFT JOIN messages ON messages.id = bookmark.message_id \
             LEFT JOIN webhook_messages ON webhook_messages.message_id = messages.id \
             WHERE bookmark.user_id = ?1 AND ({condition}) \
             ORDER BY bookmark.created_at DESC, bookmark.id DESC LIMIT ?4"
        ))?;
        let rows = statement
            .query_map(parameters, |row| Ok((read(row)?, read_original(row)?)))?
            .collect::<Result<Vec<_>, _>>()?;

        rows.into_iter()
            .map(|(mut bookmark, original)| {
                bookmark.status = self.status(user_id, &bookmark, original);
                bookmark.attachments = files_of(connection, bookmark.id, has_file)?;
                Ok(bookmark)
            })
            .collect()
    }

    fn status(
        &self,
        user_id: UserId,
        bookmark: &Bookmark,
        original: Option<Original>,
    ) -> BookmarkStatus {
        let Some(original) = original else {
            return BookmarkStatus::Deleted;
        };
        if !self.can_read(user_id, bookmark.kind, original.channel_id) {
            return BookmarkStatus::Unavailable;
        }

        if original.content.unwrap_or_default() == bookmark.content.as_deref().unwrap_or_default() {
            BookmarkStatus::Ok
        } else {
            BookmarkStatus::Edited
        }
    }

    /// Whether somebody can read a conversation, which has to be of this kind.
    pub(super) fn can_read(&self, user_id: UserId, kind: BookmarkKind, id: ConversationId) -> bool {
        const NEEDED: Permissions =
            Permissions::VIEW_CHANNEL.union(Permissions::READ_MESSAGE_HISTORY);

        match (kind, self.facts.conversation(id)) {
            (BookmarkKind::Channel, Some(Conversation::Channel(..))) => {
                self.channel_with(user_id, id, NEEDED).is_ok()
            }
            (BookmarkKind::Dm, Some(Conversation::Dm(dm))) => dm.is_member(user_id),
            _ => false,
        }
    }
}

fn read(row: &Row<'_>) -> rusqlite::Result<Bookmark> {
    let author_id: UserId = row.get(6)?;
    let has_account: bool = row.get(12)?;

    Ok(Bookmark {
        id: row.get(0)?,
        kind: if row.get_ref(1)?.as_str()? == BookmarkKind::Dm.stored() {
            BookmarkKind::Dm
        } else {
            BookmarkKind::Channel
        },
        message_id: row.get(2)?,
        channel_id: row.get(3)?,
        space_id: row.get(4)?,
        content: row.get(5)?,
        // Accounts keep their row when they are deleted, so what has none is a webhook.
        author_id: if has_account {
            AuthorId::Account(author_id)
        } else {
            AuthorId::Webhook(format!("webhook:{author_id}"))
        },
        author_name: row.get(7)?,
        space_name: row.get(8)?,
        channel_name: row.get(9)?,
        message_created_at: row.get(10)?,
        created_at: row.get(11)?,
        attachments: Vec::new(),
        status: BookmarkStatus::Deleted,
    })
}

fn read_original(row: &Row<'_>) -> rusqlite::Result<Option<Original>> {
    let Some(channel_id) = row.get(13)? else {
        return Ok(None);
    };
    let cards: Option<String> = row.get(15)?;
    Ok(Some(Original {
        channel_id,
        content: text_of(row.get(14)?, cards.as_deref()),
    }))
}

/// The text of a message, or of the card a webhook sent instead.
pub(super) fn text_of(content: Option<String>, cards: Option<&str>) -> Option<String> {
    content.or_else(|| {
        let cards: Vec<Embed> = serde_json::from_str(cards?).ok()?;
        text_of_cards(&cards)
    })
}

/// What the first card of a webhook that has a text says.
pub(crate) fn text_of_cards(cards: &[Embed]) -> Option<String> {
    cards
        .iter()
        .filter(|card| card.embed_type == "webhook")
        .find_map(card_text)
}

/// What a card says first: its title and description, or its author, first field or
/// last line.
fn card_text(card: &Embed) -> Option<String> {
    let parts: Vec<_> = [&card.title, &card.description]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .filter(|part| !part.is_empty())
        .collect();
    if !parts.is_empty() {
        return Some(parts.join(" \u{2013} "));
    }

    let text = |name: &str| {
        card.card
            .get(name)?
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let field = || {
        let field = card.card.get("fields")?.get(0)?;
        Some(format!(
            "{}: {}",
            field.get("name")?.as_str()?,
            field.get("value")?.as_str()?
        ))
    };
    text("author").or_else(field).or_else(|| text("footer"))
}

fn files_of(
    connection: &Connection,
    id: ItemId,
    has_file: &dyn Fn(&str) -> bool,
) -> Result<Vec<BookmarkedFile>> {
    // A copy of its own comes before the file of the message.
    let files = connection
        .prepare_cached(
            "SELECT id, original_name, mimetype, size, width, height, duration, playable, \
                    coalesce(filename, source_filename), \
                    iif(filename IS NULL, source_thumbnail_filename, thumbnail_filename) \
             FROM bookmark_attachments WHERE bookmark_id = ?1 ORDER BY position",
        )?
        .query_map([id], |row| {
            let filename = Some(row.get::<_, String>(8)?).filter(|name| has_file(name));
            let thumbnail: Option<String> = row.get(9)?;
            Ok(BookmarkedFile {
                id: row.get(0)?,
                original_name: row.get(1)?,
                mimetype: row.get(2)?,
                size: row.get(3)?,
                width: row.get(4)?,
                height: row.get(5)?,
                duration: row.get(6)?,
                playable: row.get(7)?,
                state: if filename.is_some() {
                    FileState::Available
                } else {
                    FileState::Gone
                },
                thumbnail_filename: thumbnail.filter(|name| filename.is_some() && has_file(name)),
                filename,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(files)
}

/// One bookmark, for [`App::view_bookmarks`].
pub(super) const THIS_ONE: &str = "bookmark.kind = ?2 AND bookmark.message_id = ?3";

/// Its parameters.
pub(super) const fn this_one(
    user_id: UserId,
    kind: BookmarkKind,
    message_id: MessageId,
) -> (UserId, &'static str, MessageId, u32) {
    (user_id, kind.stored(), message_id, 1)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[rstest]
    #[case::title_and_description(json!({ "title": "A", "description": "B", "author": "C" }), Some("A \u{2013} B"))]
    #[case::description(json!({ "title": "", "description": "B" }), Some("B"))]
    #[case::author(json!({ "author": "C", "footer": "F" }), Some("C"))]
    #[case::field(json!({ "fields": [{ "name": "N", "value": "V" }], "footer": "F" }), Some("N: V"))]
    #[case::footer(json!({ "footer": "F" }), Some("F"))]
    #[case::nothing(json!({}), None)]
    fn a_message_without_text_says_what_its_card_says(
        #[case] card: serde_json::Value,
        #[case] text: Option<&str>,
    ) {
        let mut embed = json!({
            "id": "1", "messageId": null, "dmMessageId": null, "url": "", "embedType": "webhook",
            "provider": null, "title": null, "description": null, "image": null, "embedUrl": null,
            "width": null, "height": null, "color": null, "createdAt": 0,
        });
        for (name, value) in card.as_object().unwrap() {
            embed[name] = value.clone();
        }

        let cards = json!([embed]).to_string();

        assert_eq!(text_of(None, Some(&cards)).as_deref(), text);
        assert_eq!(
            text_of(Some("own".to_owned()), Some(&cards)).as_deref(),
            Some("own")
        );
    }
}
