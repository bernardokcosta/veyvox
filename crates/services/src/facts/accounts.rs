use std::{collections::HashMap, sync::Arc};

use veyvox_domain::ids::UserId;
use veyvox_store::rusqlite::{Connection, OptionalExtension, Row};

use crate::Result;

/// What has to be known about an account to let it in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct Account {
    /// The name it signs in with.
    pub username: String,
    /// Whether it administers the instance.
    pub is_admin: bool,
    /// Whether a program uses it.
    pub is_bot: bool,
    /// Whether only its id is left.
    pub is_deleted: bool,
    /// Whether it has tokens of its own kind, which ends the sessions a bot had before.
    pub has_bot_tokens: bool,
    /// Whether other players may be connected to it directly.
    pub takes_direct_connections: bool,
    /// Sessions from before this time are over.
    pub password_changed_at: Option<i64>,
}

const SELECT: &str = "SELECT id, username, is_admin, is_bot, is_deleted, password_changed_at, direct_connections, \
    is_bot AND EXISTS (SELECT 1 FROM bot_tokens WHERE bot_id = users.id) AS has_bot_tokens FROM users";

pub(super) fn load_all(connection: &Connection) -> Result<HashMap<UserId, Arc<Account>>> {
    let accounts = connection
        .prepare(SELECT)?
        .query_map([], |row| Ok((row.get("id")?, Arc::new(read(row)?))))?
        .collect::<Result<_, _>>()?;
    Ok(accounts)
}

pub(super) fn load(connection: &Connection, user_id: UserId) -> Result<Option<Account>> {
    let account = connection
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([user_id], read)
        .optional()?;
    Ok(account)
}

fn read(row: &Row<'_>) -> veyvox_store::rusqlite::Result<Account> {
    Ok(Account {
        username: row.get("username")?,
        is_admin: row.get("is_admin")?,
        is_bot: row.get("is_bot")?,
        is_deleted: row.get("is_deleted")?,
        has_bot_tokens: row.get("has_bot_tokens")?,
        takes_direct_connections: row.get("direct_connections")?,
        password_changed_at: row.get("password_changed_at")?,
    })
}
