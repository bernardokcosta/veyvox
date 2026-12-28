//! Finding messages in a conversation, and the messages around one.
//!
//! A search reads the messages of one conversation, newest first. That is faster than
//! a full-text index where most searches happen, in a conversation of some thousand
//! messages: an index covers the whole instance, so a common word finds many messages
//! that are elsewhere. It would also double or triple the size of the database.

use serde::Serialize;
use veyvox_domain::{
    ids::{ConversationId, MessageId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, Message};
use veyvox_store::rusqlite::{Connection, OptionalExtension, params};

use super::{
    history::load_around,
    view::{MessageRow, MessageViews},
};
use crate::{App, Failure, Result};

const LIMIT_DEFAULT: usize = 25;
const LIMIT_MAX: usize = 50;

/// What reading a channel's past takes.
const READ: Permissions = Permissions::VIEW_CHANNEL.union(Permissions::READ_MESSAGE_HISTORY);

/// In a channel, what the server wrote is no text to search.
const IN_CHANNEL: &str = "type = 'user'";
/// In a direct conversation only notices about pins are left out: they are on no list.
const IN_DM: &str = "NOT EXISTS (SELECT 1 FROM dm_pin_notices WHERE message_id = messages.id)";

/// A sticker is stored as its address, which nobody wrote.
const NO_STICKER: &str = "content NOT GLOB 'sticker:http*://*/api/stickers/assets/*.webp'";

/// What to look for. Everything given has to be true of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// A part of its text, in upper or lower case.
    pub text: Option<String>,
    /// The name its author signs in with.
    pub from: Option<String>,
    /// What is in it.
    pub has: Option<Contained>,
    /// It is older than this day or time.
    pub before: Option<String>,
    /// It is newer than this day or time.
    pub after: Option<String>,
    /// How many found messages to skip.
    pub offset: usize,
    /// How many to answer with at most.
    pub limit: Option<usize>,
}

/// What a message can have in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Contained {
    File,
    Image,
    Link,
}

impl Contained {
    /// What clients call it. Nothing else is looked for.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "file" => Some(Self::File),
            "image" => Some(Self::Image),
            "link" => Some(Self::Link),
            _ => None,
        }
    }

    const fn condition(self) -> &'static str {
        match self {
            Self::File => "EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id)",
            Self::Image => {
                "EXISTS (SELECT 1 FROM attachments WHERE message_id = messages.id AND mimetype LIKE 'image/%')"
            }
            Self::Link => "(content LIKE '%http://%' OR content LIKE '%https://%')",
        }
    }
}

/// `GET /channels/{id}/search` and its direct-message twin.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// The messages, newest first.
    pub results: Vec<Message>,
    /// How many there are together.
    pub total_count: usize,
}

impl App {
    /// Searches a channel.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `missing_permission` whoever may not read
    /// its past.
    pub async fn search_channel(
        &self,
        user_id: UserId,
        id: ConversationId,
        search: Search,
    ) -> Result<Found> {
        self.channel_with(user_id, id, READ)?;
        self.search_in(id, false, search).await
    }

    /// Searches a direct conversation.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`.
    pub async fn search_dm(
        &self,
        user_id: UserId,
        id: ConversationId,
        search: Search,
    ) -> Result<Found> {
        self.dm_for(user_id, id)?;
        self.search_in(id, true, search).await
    }

    async fn search_in(&self, id: ConversationId, is_dm: bool, search: Search) -> Result<Found> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let found = find(connection, id, is_dm, &search)?;
                let limit = search.limit.unwrap_or(LIMIT_DEFAULT).clamp(1, LIMIT_MAX);
                let page = found.iter().skip(search.offset).take(limit);

                let rows = page
                    .filter_map(|id| MessageRow::load(connection, *id).transpose())
                    .collect::<Result<Vec<_>>>()?;
                Ok::<_, Failure>(Found {
                    results: MessageViews::new(connection, &app.presence, is_dm).all(rows)?,
                    total_count: found.len(),
                })
            })
            .await
    }

    /// The messages of a channel around one of them, oldest first.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found`, and like [`App::search_channel`].
    pub async fn channel_around(
        &self,
        user_id: UserId,
        id: ConversationId,
        message_id: MessageId,
        limit: Option<u32>,
    ) -> Result<Vec<Message>> {
        self.channel_with(user_id, id, READ)?;
        self.load_around(id, false, message_id, limit).await
    }

    /// The messages of a direct conversation around one of them, oldest first.
    ///
    /// # Errors
    ///
    /// Refuses with `message_not_found` or `not_dm_member`.
    pub async fn dm_around(
        &self,
        user_id: UserId,
        id: ConversationId,
        message_id: MessageId,
        limit: Option<u32>,
    ) -> Result<Vec<Message>> {
        self.dm_for(user_id, id)?;
        self.load_around(id, true, message_id, limit).await
    }

    async fn load_around(
        &self,
        id: ConversationId,
        is_dm: bool,
        message_id: MessageId,
        limit: Option<u32>,
    ) -> Result<Vec<Message>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let rows = load_around(connection, id, message_id, limit)?
                    .ok_or(ErrorCode::MessageNotFound)?;
                MessageViews::new(connection, &app.presence, is_dm).all(rows)
            })
            .await
    }
}

/// Every message that fits, newest first. Counting them means reading all of them, so
/// the page is cut from the same list.
fn find(
    connection: &Connection,
    id: ConversationId,
    is_dm: bool,
    search: &Search,
) -> Result<Vec<MessageId>> {
    let author: Option<UserId> = match given(search.from.as_ref()) {
        Some(name) => match load_author(connection, name)? {
            Some(author) => Some(author),
            None => return Ok(Vec::new()),
        },
        None => None,
    };
    let pattern = given(search.text.as_ref()).map(contains);
    let before = load_time(connection, search.before.as_deref())?;
    let after = load_time(connection, search.after.as_deref())?;

    let has = search.has.map_or("true", Contained::condition);
    let is_text = pattern.is_some() || search.has == Some(Contained::Link);
    let found = connection
        .prepare_cached(&format!(
            "SELECT id FROM messages WHERE conversation_id = ?1 AND {kind} \
             AND (?2 IS NULL OR user_id = ?2) \
             AND (?3 IS NULL OR created_at < ?3) AND (?4 IS NULL OR created_at > ?4) \
             AND (?5 IS NULL OR content LIKE ?5 ESCAPE '\\') AND {has} AND {no_sticker} ORDER BY id DESC",
            kind = if is_dm { IN_DM } else { IN_CHANNEL },
            no_sticker = if is_text { NO_STICKER } else { "true" },
        ))?
        .query_map(params![id, author, before, after, pattern], |row| {
            row.get(0)
        })?
        .collect::<Result<_, _>>()?;
    Ok(found)
}

fn given(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

/// A pattern for `LIKE` that finds the text itself, whatever is in it.
fn contains(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

fn load_author(connection: &Connection, name: &str) -> Result<Option<UserId>> {
    let author = connection
        .prepare_cached("SELECT id FROM users WHERE username = ?1 COLLATE NOCASE LIMIT 1")?
        .query_row([name], |row| row.get(0))
        .optional()?;
    Ok(author)
}

/// A day (its start, in UTC) or a time as in ISO 8601. Anything else is not looked at.
fn load_time(connection: &Connection, text: Option<&str>) -> Result<Option<i64>> {
    // SQLite would take a bare number for a day of the Julian calendar.
    let Some(text) = text.filter(|text| text.as_bytes().get(4) == Some(&b'-')) else {
        return Ok(None);
    };

    let time = connection
        .prepare_cached("SELECT CAST(round(unixepoch(?1, 'subsec') * 1000) AS INTEGER)")?
        .query_row([text], |row| row.get(0))?;
    Ok(time)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::a_day("2026-01-05", Some(1_767_571_200_000))]
    #[case::a_time("2026-01-05T10:00:00.250Z", Some(1_767_607_200_250))]
    #[case::no_such_day("2026-13-05", None)]
    #[case::a_number("2026", None)]
    #[case::a_word("yesterday", None)]
    fn a_time_is_read_as_clients_write_it(#[case] text: &str, #[case] expected: Option<i64>) {
        let connection = Connection::open_in_memory().unwrap();

        assert_eq!(load_time(&connection, Some(text)).unwrap(), expected);
    }

    #[test]
    fn a_pattern_finds_what_was_typed() {
        assert_eq!(contains(r"100%_\"), r"%100\%\_\\%");
    }
}
