//! Pages of a conversation.

use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::Connection;

use super::view::MessageRow;
use crate::Result;

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;

/// Which part of a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    from: From,
    limit: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    Newest,
    Before(MessageId),
    After(MessageId),
}

impl Page {
    /// Reads the parameters of a request. An empty cursor is none; a limit that is no
    /// number is the usual one.
    ///
    /// # Errors
    ///
    /// Refuses with `paging_cursor_conflict` or `validation_failed`.
    pub fn parse(before: Option<&str>, after: Option<&str>, limit: Option<&str>) -> Result<Self> {
        let cursor = |text: Option<&str>| -> Result<Option<MessageId>, ErrorCode> {
            text.filter(|text| !text.is_empty())
                .map(|text| text.parse().map_err(|_| ErrorCode::ValidationFailed))
                .transpose()
        };
        let from = match (cursor(before)?, cursor(after)?) {
            (None, None) => From::Newest,
            (Some(before), None) => From::Before(before),
            (None, Some(after)) => From::After(after),
            (Some(_), Some(_)) => return Err(ErrorCode::PagingCursorConflict.into()),
        };
        let limit = limit
            .and_then(|limit| limit.parse().ok())
            .filter(|limit| *limit > 0)
            .unwrap_or(DEFAULT_LIMIT);

        Ok(Self {
            from,
            limit: limit.min(MAX_LIMIT),
        })
    }

    /// Its messages, oldest first.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub fn load(self, connection: &Connection, id: ConversationId) -> Result<Vec<MessageRow>> {
        let (condition, order, cursor) = match self.from {
            From::Newest => ("id > ?2", "DESC", MessageId::new(0)),
            From::Before(cursor) => ("id < ?2", "DESC", cursor),
            From::After(cursor) => ("id > ?2", "ASC", cursor),
        };

        let mut messages = connection
            .prepare_cached(&format!(
                "SELECT {} FROM messages WHERE conversation_id = ?1 AND {condition} ORDER BY id {order} LIMIT ?3",
                MessageRow::COLUMNS
            ))?
            .query_map((id, cursor, self.limit), MessageRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        messages.sort_unstable_by_key(|message| message.id);
        Ok(messages)
    }
}

/// The messages around one, which is among them, oldest first. `None` if it is not in
/// this conversation.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_around(
    connection: &Connection,
    id: ConversationId,
    message_id: MessageId,
    limit: Option<u32>,
) -> Result<Option<Vec<MessageRow>>> {
    let limit = limit.filter(|limit| *limit > 0).unwrap_or(DEFAULT_LIMIT);
    let half = limit.min(MAX_LIMIT) / 2;
    let is_here = MessageRow::load(connection, message_id)?
        .is_some_and(|message| message.conversation_id == id);
    if !is_here {
        return Ok(None);
    }

    let until = Page {
        from: From::Before(MessageId::new(message_id.get() + 1)),
        limit: half + 1,
    };
    let after = Page {
        from: From::After(message_id),
        limit: half,
    };
    let mut messages = until.load(connection, id)?;
    messages.extend(after.load(connection, id)?);
    Ok(Some(messages))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(None, 50)]
    #[case(Some("10"), 10)]
    #[case(Some("0"), 50)]
    #[case(Some("1000"), 100)]
    #[case(Some("many"), 50)]
    fn a_limit_is_kept_in_range(#[case] limit: Option<&str>, #[case] expected: u32) {
        assert_eq!(Page::parse(None, Some(""), limit).unwrap().limit, expected);
    }

    #[test]
    fn a_page_has_one_cursor_at_most() {
        assert!(Page::parse(Some("1"), Some("2"), None).is_err());
        assert!(Page::parse(Some("x"), None, None).is_err());
    }
}
