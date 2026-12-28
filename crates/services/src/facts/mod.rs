//! What the server has to know all the time: who has an account, who is in which
//! space with which roles, and what those roles may do.
//!
//! It is read from the database at the start and kept in memory, so that asking for
//! a permission, or for everybody who can see a channel, costs no query. A change
//! goes to the database first and here right after it is stored
//! ([`Write::after_commit`]).
//!
//! What a reader gets is a snapshot. It stays as it was while others change.

mod accounts;
mod dms;
mod friends;
mod space;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use parking_lot::RwLock;
use veyvox_domain::ids::{ConversationId, RoleId, SpaceId, UserId};
use veyvox_store::{Write, rusqlite::Connection};

pub use accounts::Account;
pub use dms::Dm;
pub use space::{Channel, Role, Seat, Silence, Silenced, Space};

use self::friends::Friends;
use crate::Result;

/// The facts. Cheap to clone; all clones are the same.
#[derive(Clone, Default)]
pub struct Facts(Arc<Tables>);

#[derive(Default)]
struct Tables {
    accounts: RwLock<HashMap<UserId, Arc<Account>>>,
    spaces: RwLock<Spaces>,
    dms: RwLock<Dms>,
    friends: RwLock<Friends>,
}

#[derive(Default)]
struct Dms {
    by_id: HashMap<ConversationId, Arc<Dm>>,
    by_member: HashMap<UserId, HashSet<ConversationId>>,
}

impl Dms {
    fn insert(&mut self, dm: Dm) {
        self.remove(dm.id);
        for member in dm.member_ids() {
            self.by_member.entry(member).or_default().insert(dm.id);
        }
        self.by_id.insert(dm.id, Arc::new(dm));
    }

    fn remove(&mut self, id: ConversationId) {
        if let Some(old) = self.by_id.remove(&id) {
            for member in old.member_ids() {
                if let Some(ids) = self.by_member.get_mut(&member) {
                    ids.remove(&id);
                }
            }
        }
    }
}

#[derive(Default)]
struct Spaces {
    by_id: HashMap<SpaceId, Arc<Space>>,
    by_channel: HashMap<ConversationId, SpaceId>,
}

impl Spaces {
    fn insert(&mut self, space: Arc<Space>) {
        self.remove(space.id);
        self.by_channel
            .extend(space.channels.keys().map(|channel| (*channel, space.id)));
        self.by_id.insert(space.id, space);
    }

    fn remove(&mut self, space_id: SpaceId) {
        if let Some(old) = self.by_id.remove(&space_id) {
            for channel in old.channels.keys() {
                self.by_channel.remove(channel);
            }
        }
    }
}

impl Facts {
    pub(crate) fn load(connection: &Connection) -> Result<Self> {
        let facts = Self::default();
        *facts.0.accounts.write() = accounts::load_all(connection)?;
        *facts.0.friends.write() = Friends::load(connection)?;

        let mut dms = facts.0.dms.write();
        for dm in dms::load_all(connection)? {
            dms.insert(dm);
        }
        drop(dms);

        let mut spaces = facts.0.spaces.write();
        for space in space::load_all(connection)? {
            spaces.insert(Arc::new(space));
        }
        drop(spaces);

        Ok(facts)
    }

    /// An account, deleted ones included.
    #[must_use]
    pub fn account(&self, user_id: UserId) -> Option<Arc<Account>> {
        self.0.accounts.read().get(&user_id).cloned()
    }

    /// Whether the account administers the instance.
    #[must_use]
    pub fn is_admin(&self, user_id: UserId) -> bool {
        self.0
            .accounts
            .read()
            .get(&user_id)
            .is_some_and(|account| account.is_admin && !account.is_deleted)
    }

    /// A space.
    #[must_use]
    pub fn space(&self, space_id: SpaceId) -> Option<Arc<Space>> {
        self.0.spaces.read().by_id.get(&space_id).cloned()
    }

    /// A space as `connection` sees it. In a write this has what other writes just
    /// changed, which [`Facts::space`] has only once they are stored. It reads the whole
    /// space, so it is for changes of who may do what, which are rare.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn read_space(connection: &Connection, space_id: SpaceId) -> Result<Option<Space>> {
        space::load(connection, space_id)
    }

    /// The space a channel is in.
    #[must_use]
    pub fn space_of(&self, channel_id: ConversationId) -> Option<Arc<Space>> {
        let spaces = self.0.spaces.read();
        spaces
            .by_id
            .get(spaces.by_channel.get(&channel_id)?)
            .cloned()
    }

    /// The spaces somebody is in, oldest first.
    #[must_use]
    pub fn spaces_of(&self, user_id: UserId) -> Vec<Arc<Space>> {
        let mut spaces: Vec<_> = self
            .0
            .spaces
            .read()
            .by_id
            .values()
            .filter(|space| space.members.contains_key(&user_id))
            .cloned()
            .collect();
        spaces.sort_unstable_by_key(|space| space.id);
        spaces
    }

    /// A direct conversation.
    #[must_use]
    pub fn dm(&self, id: ConversationId) -> Option<Arc<Dm>> {
        self.0.dms.read().by_id.get(&id).cloned()
    }

    /// The direct conversations somebody is in, closed ones included.
    #[must_use]
    pub fn dms_of(&self, user_id: UserId) -> Vec<Arc<Dm>> {
        let dms = self.0.dms.read();
        dms.by_member
            .get(&user_id)
            .into_iter()
            .flatten()
            .filter_map(|id| dms.by_id.get(id).cloned())
            .collect()
    }

    /// Somebody's friends.
    #[must_use]
    pub fn friends_of(&self, user_id: UserId) -> Vec<UserId> {
        self.0.friends.read().of(user_id).collect()
    }

    /// Everybody who sees an account somewhere: they share a space or a direct
    /// conversation with it, or are its friends. Without the account itself.
    #[must_use]
    pub fn acquaintances(&self, user_id: UserId) -> HashSet<UserId> {
        let mut known: HashSet<_> = self.friends_of(user_id).into_iter().collect();
        for space in self.spaces_of(user_id) {
            known.extend(space.members.keys());
        }
        for dm in self.dms_of(user_id) {
            known.extend(dm.member_ids());
        }
        known.remove(&user_id);
        known
    }

    /// Publishes, once stored, that two accounts are friends, or that they are not.
    pub fn set_friends(
        &self,
        write: &mut Write<'_>,
        one: UserId,
        other: UserId,
        are_friends: bool,
    ) {
        let facts = self.clone();
        write.after_commit(move || {
            let mut friends = facts.0.friends.write();
            if are_friends {
                friends.add(one, other);
            } else {
                friends.remove(one, other);
            }
        });
    }

    /// Reads the account again, as `write` left it, and publishes it once stored.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn refresh_account(&self, write: &mut Write<'_>, user_id: UserId) -> Result<()> {
        let account = accounts::load(write, user_id)?;
        let facts = self.clone();
        write.after_commit(move || {
            let mut accounts = facts.0.accounts.write();
            match account {
                Some(account) => accounts.insert(user_id, Arc::new(account)),
                None => accounts.remove(&user_id),
            };
        });
        Ok(())
    }

    /// Reads the space again, as `write` left it, and publishes it once stored. For
    /// every change to its roles, channels, categories or overrides, and for its end.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn refresh_space(&self, write: &mut Write<'_>, space_id: SpaceId) -> Result<()> {
        let space = space::load(write, space_id)?;
        let facts = self.clone();
        write.after_commit(move || {
            let mut spaces = facts.0.spaces.write();
            match space {
                Some(space) => spaces.insert(Arc::new(space)),
                None => spaces.remove(space_id),
            }
        });
        Ok(())
    }

    /// Publishes, once stored, that somebody is in the space with these roles, or
    /// with `None` that they left. Cheaper than reading a large space again.
    pub fn set_member(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        user_id: UserId,
        roles: Option<Vec<RoleId>>,
    ) {
        let facts = self.clone();
        write.after_commit(move || {
            if let Some(space) = facts.0.spaces.write().by_id.get_mut(&space_id) {
                let space = Arc::make_mut(space);
                if let Some(roles) = roles {
                    space.members.insert(user_id, roles.into());
                } else {
                    space.members.remove(&user_id);
                    space.silenced.retain(|(whom, _), _| *whom != user_id);
                }
            }
        });
    }

    /// Publishes, once stored, that a moderator muted or deafened somebody, or let
    /// them again.
    pub fn set_silenced(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        seat: Seat,
        silence: Silence,
        on: bool,
    ) {
        let facts = self.clone();
        write.after_commit(move || {
            if let Some(space) = facts.0.spaces.write().by_id.get_mut(&space_id) {
                let silenced = &mut Arc::make_mut(space).silenced;
                let current = silenced.entry(seat).or_default();
                current.set(silence, on);
                if *current == Silenced::default() {
                    silenced.remove(&seat);
                }
            }
        });
    }

    /// Reads the direct conversation again, as `write` left it, and publishes it
    /// once stored.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn refresh_dm(&self, write: &mut Write<'_>, id: ConversationId) -> Result<()> {
        let dm = dms::load(write, id)?;
        let facts = self.clone();
        write.after_commit(move || {
            let mut dms = facts.0.dms.write();
            match dm {
                Some(dm) => dms.insert(dm),
                None => dms.remove(id),
            }
        });
        Ok(())
    }
}
