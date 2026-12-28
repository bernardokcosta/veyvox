//! Direct conversations, between two people or in a group.

pub mod group;
pub mod invite;
pub mod members;
pub mod messages;
pub mod open;
pub mod sidebar;
pub(crate) mod system;
mod upkeep;
pub mod view;

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{DmChannel, ErrorCode};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use self::view::load_dm;
use crate::{App, Refusal, Result, accounts::ProfileRow, facts::Dm, social::are_friends};

/// How many people a group has at most.
const MAX_MEMBERS: usize = 10;

impl App {
    /// The conversation as `connection` has it, which inside of a write is ahead of
    /// the facts.
    fn view_dm(&self, connection: &Connection, id: ConversationId) -> Result<DmChannel> {
        let dm = Dm::load(connection, id)?.ok_or(ErrorCode::DmNotFound)?;
        load_dm(connection, &self.presence, &dm)?.ok_or_else(|| ErrorCode::DmNotFound.into())
    }
}

/// The conversation, for somebody who is in it, closed or not.
///
/// It is read from the database and not from the facts: those change after the
/// commit, and somebody can be removed earlier in the same transaction.
///
/// # Errors
///
/// Refuses with `not_dm_member`.
pub(crate) fn dm_of(connection: &Connection, id: ConversationId, user_id: UserId) -> Result<Dm> {
    Dm::load(connection, id)?
        .filter(|dm| dm.is_member(user_id))
        .ok_or_else(|| ErrorCode::NotDmMember.into())
}

/// The group, for somebody who is in it.
///
/// # Errors
///
/// Refuses with `dm_not_found`, `not_dm_member` or `dm_not_group`.
fn group_of(connection: &Connection, id: ConversationId, user_id: UserId) -> Result<Dm> {
    let dm = Dm::load(connection, id)?
        .filter(|dm| !dm.is_deleted)
        .ok_or(ErrorCode::DmNotFound)?;

    if !dm.is_member(user_id) {
        return Err(ErrorCode::NotDmMember.into());
    }
    if !dm.is_group() {
        return Err(ErrorCode::DmNotGroup.into());
    }
    Ok(dm)
}

/// The group, for the one who runs it.
///
/// # Errors
///
/// Like [`group_of`], and refuses with `dm_owner_only`.
fn own_group(connection: &Connection, id: ConversationId, user_id: UserId) -> Result<Dm> {
    let dm = group_of(connection, id, user_id)?;

    if dm.owner_id != Some(user_id) {
        return Err(ErrorCode::DmOwnerOnly.into());
    }
    Ok(dm)
}

/// An account somebody still uses.
fn live_account(connection: &Connection, user_id: UserId) -> Result<Option<ProfileRow>> {
    Ok(ProfileRow::load(connection, user_id)?.filter(|account| !account.is_deleted()))
}

/// Refuses to put somebody into a group who is neither a friend of `user_id` nor a
/// bot of theirs.
fn check_may_add(connection: &Connection, user_id: UserId, added: &ProfileRow) -> Result<()> {
    if are_friends(connection, user_id, added.id())? || is_own_bot(connection, user_id, added.id())?
    {
        return Ok(());
    }

    Err(Refusal::new(ErrorCode::NotAFriend)
        .with("name", added.shown_name())
        .into())
}

fn is_own_bot(connection: &Connection, owner_id: UserId, bot_id: UserId) -> Result<bool> {
    let owner = connection
        .prepare_cached("SELECT bot_owner_id FROM users WHERE id = ?1 AND is_bot = 1")?
        .query_row([bot_id], |row| row.get::<_, Option<UserId>>(0))
        .optional()?;
    Ok(owner.flatten() == Some(owner_id))
}
