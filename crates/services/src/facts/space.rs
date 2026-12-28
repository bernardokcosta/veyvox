use std::collections::{BTreeMap, HashMap};

use veyvox_domain::{
    ids::{CategoryId, ConversationId, RoleId, SpaceId, UserId},
    permissions::{
        AssignedRole, Authority, ChannelOverrides, HierarchyStanding, OverrideRow, OverrideRule,
        OverrideTarget, Permissions, RolePosition, ScopeOverrides, Subject, resolve,
        top_role_position,
    },
};
use veyvox_protocol::ChannelKind;
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::Result;

/// A space: its structure and who is in it.
#[derive(Debug, Clone)]
pub struct Space {
    /// Its id.
    pub id: SpaceId,
    /// Who owns it.
    pub owner_id: UserId,
    /// Its roles, the one everybody has included.
    pub roles: HashMap<RoleId, Role>,
    /// The overrides of its categories.
    pub categories: HashMap<CategoryId, ScopeOverrides>,
    /// Its channels.
    pub channels: BTreeMap<ConversationId, Channel>,
    /// Everybody in it and their roles, without the one everybody has.
    pub members: HashMap<UserId, Box<[RoleId]>>,
    /// Where people are moved who do nothing in a call. Nobody has `SPEAK` there, not
    /// even who has every permission, so ask for it with [`Permissions::contains`].
    pub afk_channel_id: Option<ConversationId>,
    /// Whom moderators muted or deafened. For a bot that is in several channels, one
    /// by one.
    pub silenced: HashMap<Seat, Silenced>,
}

/// Whose voice moderators act on: a person anywhere in the space, or a bot in one of
/// its channels.
pub type Seat = (UserId, Option<ConversationId>);

/// What moderators took away from somebody in calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Silenced {
    /// Nobody hears them.
    pub muted: bool,
    /// They hear nobody.
    pub deafened: bool,
}

/// One of the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Silence {
    /// See [`Silenced::muted`].
    Mute,
    /// See [`Silenced::deafened`].
    Deafen,
}

impl Silence {
    /// How it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mute => "mute",
            Self::Deafen => "deafen",
        }
    }
}

impl Silenced {
    /// Imposes one of them or lifts it.
    pub const fn set(&mut self, silence: Silence, on: bool) {
        match silence {
            Silence::Mute => self.muted = on,
            Silence::Deafen => self.deafened = on,
        }
    }
}

/// A role of a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    /// Higher ones outrank lower ones.
    pub position: RolePosition,
    /// What it allows.
    pub permissions: Permissions,
    /// Whether anybody can mention it.
    pub mentionable: bool,
}

/// A channel of a space.
#[derive(Debug, Clone)]
pub struct Channel {
    /// What it is for.
    pub kind: ChannelKind,
    /// Its category.
    pub category_id: Option<CategoryId>,
    /// Its overrides and those of its category.
    pub overrides: ChannelOverrides,
}

impl Space {
    /// What somebody may do in the space, without looking at a channel.
    #[must_use]
    pub fn permissions(&self, user_id: UserId, is_admin: bool) -> Permissions {
        self.resolve(user_id, is_admin, None)
    }

    /// What somebody may do in a channel. Nothing, if it is not one of this space.
    #[must_use]
    pub fn permissions_in(
        &self,
        channel_id: ConversationId,
        user_id: UserId,
        is_admin: bool,
    ) -> Permissions {
        let own = self
            .channels
            .get(&channel_id)
            .map_or(Permissions::empty(), |channel| {
                self.resolve(user_id, is_admin, Some(&channel.overrides))
            });

        // Not even for the owner.
        if self.afk_channel_id == Some(channel_id) {
            own.difference(Permissions::SPEAK)
        } else {
            own
        }
    }

    /// Whether somebody can see a channel.
    #[must_use]
    pub fn can_view(&self, channel_id: ConversationId, user_id: UserId, is_admin: bool) -> bool {
        self.permissions_in(channel_id, user_id, is_admin)
            .allows(Permissions::VIEW_CHANNEL)
    }

    /// Whether a channel is hidden from whoever has no other role.
    #[must_use]
    pub fn is_private(&self, channel_id: ConversationId) -> bool {
        self.channels
            .get(&channel_id)
            .is_some_and(|channel| channel.overrides.channel.is_hidden_from_everyone(self.id))
    }

    /// Whether a category is.
    #[must_use]
    pub fn is_private_category(&self, category_id: CategoryId) -> bool {
        self.categories
            .get(&category_id)
            .is_some_and(|overrides| overrides.is_hidden_from_everyone(self.id))
    }

    /// Where somebody stands among the others.
    #[must_use]
    pub fn standing(&self, user_id: UserId, is_admin: bool) -> HierarchyStanding {
        let authority = if user_id == self.owner_id {
            Authority::Owner
        } else if is_admin {
            Authority::InstanceAdmin
        } else {
            Authority::Member
        };
        let positions = self
            .roles_of(user_id)
            .iter()
            .filter_map(|id| self.roles.get(id).map(|role| (*id, role.position)));

        HierarchyStanding {
            authority,
            top_position: top_role_position(positions, self.id),
        }
    }

    /// The roles somebody has, without the one everybody has.
    #[must_use]
    pub fn roles_of(&self, user_id: UserId) -> &[RoleId] {
        self.members.get(&user_id).map_or(&[], |roles| roles)
    }

    fn resolve(
        &self,
        user_id: UserId,
        is_admin: bool,
        overrides: Option<&ChannelOverrides>,
    ) -> Permissions {
        let everyone = self
            .roles
            .get(&self.id.everyone_role())
            .map_or(Permissions::empty(), |role| role.permissions);

        if user_id == self.owner_id {
            return resolve(Subject::Owner, everyone, overrides, self.id);
        }
        if is_admin {
            return resolve(Subject::InstanceAdmin, everyone, overrides, self.id);
        }
        let Some(roles) = self.members.get(&user_id) else {
            return resolve(Subject::Outsider, everyone, overrides, self.id);
        };

        let roles: Vec<_> = roles
            .iter()
            .map(|id| AssignedRole {
                id: *id,
                permissions: self.roles.get(id).map(|role| role.permissions),
            })
            .collect();
        resolve(
            Subject::Member {
                user_id,
                roles: &roles,
            },
            everyone,
            overrides,
            self.id,
        )
    }
}

pub(super) fn load_all(connection: &Connection) -> Result<Vec<Space>> {
    let ids = connection
        .prepare("SELECT id FROM spaces ORDER BY id")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<SpaceId>, _>>()?;

    ids.into_iter()
        .filter_map(|id| load(connection, id).transpose())
        .collect()
}

pub(super) fn load(connection: &Connection, id: SpaceId) -> Result<Option<Space>> {
    let found = connection
        .prepare_cached("SELECT owner_id, afk_channel_id FROM spaces WHERE id = ?1")?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((owner_id, afk_channel_id)) = found else {
        return Ok(None);
    };

    let roles = connection
        .prepare_cached(
            "SELECT id, position, permissions, mentionable FROM roles WHERE space_id = ?1",
        )?
        .query_map([id], |row| {
            Ok((
                row.get(0)?,
                Role {
                    position: row.get(1)?,
                    permissions: row.get(2)?,
                    mentionable: row.get(3)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;

    let mut category_overrides: HashMap<CategoryId, ScopeOverrides> = load_overrides(
        connection,
        "SELECT category_id, target_type, target_id, allow, deny FROM category_overrides \
         WHERE category_id IN (SELECT id FROM channel_categories WHERE space_id = ?1)",
        id,
    )?;
    let categories: HashMap<CategoryId, ScopeOverrides> = connection
        .prepare_cached("SELECT id FROM channel_categories WHERE space_id = ?1")?
        .query_map([id], |row| row.get(0))?
        .map(|category| {
            category.map(|category| {
                (
                    category,
                    category_overrides.remove(&category).unwrap_or_default(),
                )
            })
        })
        .collect::<Result<_, _>>()?;

    let mut channel_overrides: HashMap<ConversationId, ScopeOverrides> = load_overrides(
        connection,
        "SELECT channel_id, target_type, target_id, allow, deny FROM channel_overrides \
         WHERE channel_id IN (SELECT id FROM channels WHERE space_id = ?1)",
        id,
    )?;
    let channels = connection
        .prepare_cached("SELECT id, type = 'voice', category_id FROM channels WHERE space_id = ?1")?
        .query_map([id], |row| {
            let channel_id = row.get(0)?;
            let category_id: Option<CategoryId> = row.get(2)?;
            let channel = Channel {
                kind: if row.get(1)? {
                    ChannelKind::Voice
                } else {
                    ChannelKind::Text
                },
                category_id,
                overrides: ChannelOverrides {
                    category: category_id.and_then(|category| categories.get(&category).cloned()),
                    channel: channel_overrides.remove(&channel_id).unwrap_or_default(),
                },
            };
            Ok((channel_id, channel))
        })?
        .collect::<Result<_, _>>()?;

    Ok(Some(Space {
        id,
        owner_id,
        roles,
        categories,
        channels,
        members: load_members(connection, id)?,
        afk_channel_id,
        silenced: load_silenced(connection, id)?,
    }))
}

fn load_overrides<Id: Eq + std::hash::Hash + veyvox_store::rusqlite::types::FromSql>(
    connection: &Connection,
    sql: &str,
    space_id: SpaceId,
) -> Result<HashMap<Id, ScopeOverrides>> {
    let mut rows: HashMap<Id, Vec<OverrideRow>> = HashMap::new();
    let mut statement = connection.prepare_cached(sql)?;
    let mut found = statement.query([space_id])?;

    while let Some(row) = found.next()? {
        let kind: String = row.get(1)?;
        let target: i64 = row.get(2)?;
        if let Some(target) = OverrideTarget::from_stored(&kind, target.cast_unsigned()) {
            let rule = OverrideRule {
                allow: row.get(3)?,
                deny: row.get(4)?,
            };
            rows.entry(row.get(0)?)
                .or_default()
                .push(OverrideRow { target, rule });
        }
    }

    Ok(rows
        .into_iter()
        .map(|(id, rows)| (id, rows.into_iter().collect()))
        .collect())
}

fn load_members(connection: &Connection, id: SpaceId) -> Result<HashMap<UserId, Box<[RoleId]>>> {
    let mut roles: HashMap<UserId, Vec<RoleId>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT user_id, role_id FROM member_roles WHERE space_id = ?1 AND role_id <> space_id",
    )?;
    let mut found = statement.query([id])?;
    while let Some(row) = found.next()? {
        roles.entry(row.get(0)?).or_default().push(row.get(1)?);
    }

    let members = connection
        .prepare_cached("SELECT user_id FROM space_members WHERE space_id = ?1")?
        .query_map([id], |row| row.get(0))?
        .map(|user| user.map(|user| (user, roles.remove(&user).unwrap_or_default().into())))
        .collect::<Result<_, _>>()?;
    Ok(members)
}

fn load_silenced(connection: &Connection, id: SpaceId) -> Result<HashMap<Seat, Silenced>> {
    let mut silenced: HashMap<Seat, Silenced> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT user_id, NULL, restriction_type FROM voice_restrictions WHERE space_id = ?1 \
         UNION ALL \
         SELECT bot_id, channel_id, restriction_type FROM bot_seat_restrictions \
         WHERE channel_id IN (SELECT id FROM channels WHERE space_id = ?1)",
    )?;
    let mut found = statement.query([id])?;

    while let Some(row) = found.next()? {
        let seat = silenced.entry((row.get(0)?, row.get(1)?)).or_default();
        match row.get_ref(2)?.as_str() {
            Ok("mute") => seat.muted = true,
            Ok("deafen") => seat.deafened = true,
            _ => {}
        }
    }
    Ok(silenced)
}
