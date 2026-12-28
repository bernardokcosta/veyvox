use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::Result;

/// A direct conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dm {
    /// Its id.
    pub id: ConversationId,
    /// Who runs it. Only a group has an owner.
    pub owner_id: Option<UserId>,
    /// Whether it stands for exactly two people.
    pub is_pair: bool,
    /// Whether its last member left.
    pub is_deleted: bool,
    /// Who is in it, and whether they closed it.
    pub members: Vec<(UserId, bool)>,
}

impl Dm {
    /// Reads one from the database, which inside of a write is ahead of the facts.
    pub(crate) fn load(connection: &Connection, id: ConversationId) -> Result<Option<Self>> {
        load(connection, id)
    }

    /// Whether somebody is in it, closed or not.
    #[must_use]
    pub fn is_member(&self, user_id: UserId) -> bool {
        self.members.iter().any(|(member, _)| *member == user_id)
    }

    /// Whether it is on somebody's list.
    #[must_use]
    pub fn is_open_for(&self, user_id: UserId) -> bool {
        self.members.contains(&(user_id, false))
    }

    /// Everybody in it.
    pub fn member_ids(&self) -> impl Iterator<Item = UserId> + '_ {
        self.members.iter().map(|(member, _)| *member)
    }

    /// Whether more than two people can be in it.
    #[must_use]
    pub const fn is_group(&self) -> bool {
        !self.is_pair && self.owner_id.is_some()
    }
}

pub(super) fn load_all(connection: &Connection) -> Result<Vec<Dm>> {
    let ids = connection
        .prepare("SELECT id FROM dm_channels")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<ConversationId>, _>>()?;

    ids.into_iter()
        .filter_map(|id| load(connection, id).transpose())
        .collect()
}

pub(super) fn load(connection: &Connection, id: ConversationId) -> Result<Option<Dm>> {
    let dm = connection
        .prepare_cached("SELECT owner_id, pair_key IS NOT NULL, deleted_at IS NOT NULL FROM dm_channels WHERE id = ?1")?
        .query_row([id], |row| {
            Ok(Dm { id, owner_id: row.get(0)?, is_pair: row.get(1)?, is_deleted: row.get(2)?, members: Vec::new() })
        })
        .optional()?;
    let Some(mut dm) = dm else {
        return Ok(None);
    };

    dm.members = connection
        .prepare_cached(
            "SELECT user_id, closed FROM dm_members WHERE dm_channel_id = ?1 ORDER BY user_id",
        )?
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(Some(dm))
}
