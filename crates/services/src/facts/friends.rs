use std::collections::{HashMap, HashSet};

use veyvox_domain::ids::UserId;
use veyvox_store::rusqlite::Connection;

use crate::Result;

/// Who is whose friend, seen from both sides.
#[derive(Debug, Default)]
pub(super) struct Friends(HashMap<UserId, HashSet<UserId>>);

impl Friends {
    pub(super) fn load(connection: &Connection) -> Result<Self> {
        let mut friends = Self::default();
        let mut statement = connection.prepare("SELECT user_id, friend_id FROM friends")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            friends.add(row.get(0)?, row.get(1)?);
        }
        Ok(friends)
    }

    pub(super) fn of(&self, user_id: UserId) -> impl Iterator<Item = UserId> + '_ {
        self.0.get(&user_id).into_iter().flatten().copied()
    }

    pub(super) fn add(&mut self, one: UserId, other: UserId) {
        self.0.entry(one).or_default().insert(other);
        self.0.entry(other).or_default().insert(one);
    }

    pub(super) fn remove(&mut self, one: UserId, other: UserId) {
        for (from, whom) in [(one, other), (other, one)] {
            if let Some(friends) = self.0.get_mut(&from) {
                friends.remove(&whom);
                if friends.is_empty() {
                    self.0.remove(&from);
                }
            }
        }
    }
}
