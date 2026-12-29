//! What a message says, short enough for a notification.

use std::borrow::Cow;

use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    mentions::{Part, RoleMention, parts},
};
use veyvox_protocol::{Embed, is_sticker};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::{Result, bookmarks::view::text_of_cards};

/// About what a notification shows, and well under what a push may carry.
const TEXT_MAX: usize = 200;
const NAME_MAX: usize = 80;
/// Shown for somebody who is not known.
const UNKNOWN: &str = "\u{2026}";

/// What a notification shows of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    pub text: Option<String>,
    pub is_sticker: bool,
}

/// The text of a message: names for mentions, no Markdown, and cut short.
pub(super) fn shown(
    connection: &Connection,
    content: Option<&str>,
    cards: &[Embed],
    space_id: Option<SpaceId>,
) -> Result<Shown> {
    if content.is_some_and(is_sticker) {
        return Ok(Shown {
            text: None,
            is_sticker: true,
        });
    }

    let content = content
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .map(Cow::Borrowed)
        .or_else(|| text_of_cards(cards).map(Cow::Owned))
        .unwrap_or_default();
    // Only what can still be seen: a long text of mentions costs no more than a short one.
    let start = start_of(&content, TEXT_MAX * 4);
    let mut text = String::new();
    for part in parts(start) {
        let name = match part {
            Part::Text(part) => {
                text.extend(part.chars().filter(|character| !is_mark(*character)));
                continue;
            }
            Part::Everyone(token) => {
                text.push_str(token);
                continue;
            }
            Part::User(id, _) => name_of(connection, id, space_id)?,
            Part::Role(role, _) => match space_id {
                Some(space_id) => name_of_role(connection, role, space_id)?,
                None => None,
            },
        };
        text.push('@');
        text.push_str(name.as_deref().unwrap_or(UNKNOWN));
    }

    let text = text.trim();
    Ok(Shown {
        text: (!text.is_empty()).then(|| clip(text, TEXT_MAX)),
        is_sticker: false,
    })
}

/// A name, not longer than a notification shows.
pub(super) fn short_name(name: &str) -> String {
    clip(name, NAME_MAX)
}

/// What an account is called, in a space if one is given.
pub(super) fn name_of(
    connection: &Connection,
    id: UserId,
    space_id: Option<SpaceId>,
) -> Result<Option<String>> {
    let name = connection
        .prepare_cached(
            "SELECT coalesce(nullif(space_members.nickname, ''), nullif(users.display_name, ''), users.username) \
             FROM users LEFT JOIN space_members ON space_members.user_id = users.id AND space_members.space_id = ?2 \
             WHERE users.id = ?1",
        )?
        .query_row((id, space_id), |row| row.get(0))
        .optional()?;
    Ok(name)
}

fn name_of_role(
    connection: &Connection,
    role: RoleMention,
    space_id: SpaceId,
) -> Result<Option<String>> {
    let name = match role {
        RoleMention::Owner => connection
            .prepare_cached("SELECT owner_title FROM spaces WHERE id = ?1")?
            .query_row([space_id], |row| row.get(0))
            .optional()?
            .flatten(),
        RoleMention::Role(id) => role_name(connection, id, space_id)?,
    };
    Ok(name)
}

fn role_name(connection: &Connection, id: RoleId, space_id: SpaceId) -> Result<Option<String>> {
    let name = connection
        .prepare_cached("SELECT name FROM roles WHERE id = ?1 AND space_id = ?2")?
        .query_row((id, space_id), |row| row.get(0))
        .optional()?;
    Ok(name)
}

/// The start of a text, in whole characters.
fn start_of(text: &str, max: usize) -> &str {
    let end = text.char_indices().nth(max).map(|(at, _)| at);
    end.and_then(|end| text.get(..end)).unwrap_or(text)
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().nth(max).is_none() {
        text.to_owned()
    } else {
        format!("{}\u{2026}", start_of(text, max - 1))
    }
}

/// The marks of Markdown, which a notification would show as they are.
const fn is_mark(character: char) -> bool {
    matches!(
        character,
        '*' | '_' | '~' | '`' | '>' | '#' | '-' | '[' | ']'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(clip("\u{1f600}\u{1f600}", 2), "\u{1f600}\u{1f600}");
        assert_eq!(clip("\u{1f600}\u{1f600}\u{1f600}", 2), "\u{1f600}\u{2026}");
        assert_eq!(start_of("abc", 5), "abc");
    }
}
