//! Copying a message into a bookmark.

use std::collections::HashSet;

use veyvox_domain::ids::{ConversationId, ItemId, MessageId, SpaceId, UserId};
use veyvox_protocol::{Attachment, ErrorCode, MessageKind, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{
    Bookmark, BookmarkKind,
    view::{THIS_ONE, text_of, this_one},
};
use crate::{
    App, Failure, Result,
    accounts::ProfileRow,
    clock,
    hub::Audience,
    messages::view::{MessageRow, attachments_of},
};

/// What came of saving a bookmark.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved {
    /// It is new.
    Now(Box<Bookmark>),
    /// It was there already.
    Before(Box<Bookmark>),
}

/// Where a message was written, as it was called then.
struct PlaceNames {
    space_id: Option<SpaceId>,
    space: Option<String>,
    channel: Option<String>,
}

impl App {
    /// Bookmarks a message for somebody who can read it.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found` a message that is not there or that they cannot
    /// read, which they are not told apart, and one that nobody wrote.
    pub async fn save_bookmark(
        &self,
        user_id: UserId,
        kind: BookmarkKind,
        message_id: MessageId,
    ) -> Result<Saved> {
        // Looked for before the change, which nothing slow may hold up.
        let app = self.clone();
        let files: HashSet<String> = self
            .store
            .read(move |connection| {
                Ok::<_, Failure>(
                    attachments_of(connection, message_id)?
                        .into_iter()
                        .flat_map(|file| [Some(file.filename), file.thumbnail_filename])
                        .flatten()
                        .filter(|name| app.has_file(name))
                        .collect(),
                )
            })
            .await?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let message = MessageRow::load(write, message_id)?
                    .filter(|message| app.can_read(user_id, kind, message.conversation_id))
                    .ok_or(ErrorCode::MessageNotFound)?;
                if message.kind == MessageKind::System {
                    return Err(ErrorCode::ValidationFailed.into());
                }

                let is_new = app.insert_bookmark(write, user_id, kind, &message)?;
                let bookmark = app
                    .view_bookmarks(
                        write,
                        user_id,
                        THIS_ONE,
                        this_one(user_id, kind, message_id),
                        &|name| files.contains(name),
                    )?
                    .pop()
                    .ok_or(ErrorCode::MessageNotFound)?;
                if !is_new {
                    return Ok(Saved::Before(Box::new(bookmark)));
                }

                let event = ServerEvent::BookmarkAdded {
                    bookmark: serde_json::to_value(&bookmark)
                        .map_err(|error| Failure::Broken(error.to_string()))?,
                };
                app.announce(write, Audience::User(user_id), event);
                Ok(Saved::Now(Box::new(bookmark)))
            })
            .await
    }

    /// Returns whether there was no such bookmark.
    fn insert_bookmark(
        &self,
        write: &Write<'_>,
        user_id: UserId,
        kind: BookmarkKind,
        message: &MessageRow,
    ) -> Result<bool> {
        let (author_id, author_name, cards) = author_of(write, message)?;
        let place = names_of(write, user_id, kind, message.conversation_id)?;

        let id = self.ids.next(ItemId::new);
        let inserted = write.execute(
            "INSERT INTO message_bookmarks (id, user_id, kind, message_id, channel_id, space_id, content, author_id, \
             author_name, space_name, channel_name, message_created_at, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) ON CONFLICT DO NOTHING",
            params![
                id,
                user_id,
                kind.stored(),
                message.id,
                message.conversation_id,
                place.space_id,
                text_of(message.content.clone(), cards.as_deref()),
                author_id,
                author_name,
                place.space,
                place.channel,
                message.created_at,
                clock::now(),
            ],
        )?;
        if inserted == 0 {
            return Ok(false);
        }

        for (position, file) in (0..).zip(attachments_of(write, message.id)?) {
            self.insert_file(write, id, position, &file)?;
        }
        Ok(true)
    }

    /// Keeps the name of a file, not the file: it goes when the message does.
    fn insert_file(
        &self,
        write: &Write<'_>,
        bookmark_id: ItemId,
        position: i64,
        file: &Attachment,
    ) -> Result<()> {
        write.execute(
            "INSERT INTO bookmark_attachments (id, bookmark_id, position, original_name, mimetype, size, width, \
             height, duration, playable, source_filename, source_thumbnail_filename) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                self.ids.next(ItemId::new),
                bookmark_id,
                position,
                file.original_name,
                file.mimetype,
                file.size,
                file.width,
                file.height,
                file.duration,
                file.playable,
                file.filename,
                file.thumbnail_filename,
            ],
        )?;
        Ok(())
    }
}

/// Who wrote a message, what they were called, and the cards of a webhook.
fn author_of(
    connection: &Connection,
    message: &MessageRow,
) -> Result<(ItemId, String, Option<String>)> {
    if let Some(user_id) = message.user_id {
        let profile = ProfileRow::load(connection, user_id)?.ok_or(ErrorCode::MessageNotFound)?;
        return Ok((
            ItemId::new(user_id.get()),
            profile.shown_name().to_owned(),
            None,
        ));
    }

    connection
        .query_row(
            "SELECT webhook_id, name, embeds FROM webhook_messages WHERE message_id = ?1",
            [message.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorCode::MessageNotFound.into())
}

fn names_of(
    connection: &Connection,
    user_id: UserId,
    kind: BookmarkKind,
    id: ConversationId,
) -> Result<PlaceNames> {
    if kind == BookmarkKind::Channel {
        let names = connection.query_row(
            "SELECT spaces.id, spaces.name, channels.name \
             FROM channels JOIN spaces ON spaces.id = channels.space_id WHERE channels.id = ?1",
            [id],
            |row| {
                Ok(PlaceNames {
                    space_id: row.get(0)?,
                    space: row.get(1)?,
                    channel: row.get(2)?,
                })
            },
        )?;
        return Ok(names);
    }

    let name: Option<String> =
        connection.query_row("SELECT name FROM dm_channels WHERE id = ?1", [id], |row| {
            row.get(0)
        })?;
    let name = name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let channel = match name {
        Some(name) => Some(name),
        None => names_of_others(connection, user_id, id)?,
    };
    Ok(PlaceNames {
        space_id: None,
        space: None,
        channel,
    })
}

/// What a direct conversation without a name is called: who else is in it.
fn names_of_others(
    connection: &Connection,
    user_id: UserId,
    id: ConversationId,
) -> Result<Option<String>> {
    let others = connection
        .prepare_cached(
            "SELECT user_id FROM dm_members WHERE dm_channel_id = ?1 AND user_id <> ?2 ORDER BY user_id",
        )?
        .query_map((id, user_id), |row| row.get(0))?
        .collect::<Result<Vec<UserId>, _>>()?;

    let mut names = Vec::new();
    for other in others {
        if let Some(profile) = ProfileRow::load(connection, other)? {
            names.push(profile.shown_name().to_owned());
        }
    }
    Ok((!names.is_empty()).then(|| names.join(", ")))
}
