//! Friends, and people who could become some.

pub mod friends;
pub mod people;
pub mod requests;

use veyvox_domain::ids::UserId;
use veyvox_store::rusqlite::Connection;

use crate::Result;

/// Whether two accounts are friends, whoever asked whom.
///
/// # Errors
///
/// Fails if it cannot be read.
pub(crate) fn are_friends(connection: &Connection, one: UserId, other: UserId) -> Result<bool> {
    let are_friends = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM friends WHERE (user_id = ?1 AND friend_id = ?2) \
             OR (user_id = ?2 AND friend_id = ?1))",
        )?
        .query_row((one, other), |row| row.get(0))?;
    Ok(are_friends)
}
