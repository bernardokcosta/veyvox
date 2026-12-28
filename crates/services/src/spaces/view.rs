//! Spaces as clients get them.

use std::collections::HashMap;

use veyvox_domain::{
    ids::{CategoryId, ConversationId, MessageId, RoleId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol as wire;
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row};

use crate::{
    Result,
    accounts::{PROFILE_COLUMNS, PROFILE_WIDTH, ProfileRow},
    facts::Space,
    presence::Presence,
};

/// The colour of a role that has none.
pub(super) const DEFAULT_ROLE_COLOR: &str = "#b9bbbe";

/// The columns [`read_space`] reads.
pub const SPACE_COLUMNS: &str = "spaces.id, spaces.name, spaces.icon, spaces.banner, spaces.avatar_color, \
    spaces.owner_id, spaces.owner_title, spaces.owner_hoisted, spaces.owner_color, spaces.owner_color_override, \
    spaces.owner_crown, spaces.owner_mentionable, spaces.invite_code, spaces.visibility, spaces.description, \
    spaces.afk_channel_id, spaces.afk_timeout_seconds, spaces.created_at";

/// Reads [`SPACE_COLUMNS`] from the start of the row.
///
/// # Errors
///
/// Fails if the columns are others.
pub fn read_space(row: &Row<'_>) -> rusqlite::Result<wire::Space> {
    Ok(wire::Space {
        id: row.get(0)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        banner: row.get(3)?,
        avatar_color: row.get(4)?,
        owner_id: row.get(5)?,
        owner_title: row.get(6)?,
        owner_display: wire::OwnerDisplay {
            hoisted: row.get(7)?,
            color: row.get(8)?,
            color_overrides_roles: row.get(9)?,
            crown: row.get(10)?,
            mentionable: row.get(11)?,
        },
        invite_code: row.get(12)?,
        visibility: match row.get_ref(13)?.as_str()? {
            "public" => wire::Visibility::Public,
            "request" => wire::Visibility::Request,
            _ => wire::Visibility::Private,
        },
        description: row.get(14)?,
        afk_channel_id: row.get(15)?,
        afk_timeout_seconds: row.get(16)?,
        created_at: row.get(17)?,
    })
}

/// A space without what is in it.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn load_space(connection: &Connection, id: SpaceId) -> Result<Option<wire::Space>> {
    let space = connection
        .prepare_cached(&format!("SELECT {SPACE_COLUMNS} FROM spaces WHERE id = ?1"))?
        .query_row([id], read_space)
        .optional()?;
    Ok(space)
}

/// The roles of a space, lowest first, without what they allow.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_roles(connection: &Connection, id: SpaceId) -> Result<Vec<wire::Role>> {
    let roles = connection
        .prepare_cached(
            "SELECT id, name, color, position, mentionable, hoisted, managed_bot_id, created_at FROM roles \
             WHERE space_id = ?1 ORDER BY position, id",
        )?
        .query_map([id], |row| {
            let role_id: RoleId = row.get(0)?;
            let is_everyone = role_id == id.everyone_role();
            Ok(wire::Role {
                id: role_id,
                space_id: id,
                name: row.get(1)?,
                color: row.get::<_, Option<String>>(2)?.unwrap_or_else(|| DEFAULT_ROLE_COLOR.to_owned()),
                position: row.get(3)?,
                permissions: None,
                is_everyone,
                mentionable: row.get::<_, bool>(4)? && !is_everyone,
                hoisted: row.get::<_, bool>(5)? && !is_everyone,
                managed_bot_id: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(roles)
}

/// Adds what the roles allow, for somebody who manages roles.
#[must_use]
pub fn roles_for(mut roles: Vec<wire::Role>, space: &Space, own: Permissions) -> Vec<wire::Role> {
    if own.allows(Permissions::MANAGE_ROLES) {
        for role in &mut roles {
            role.permissions = space.roles.get(&role.id).map(|role| role.permissions);
        }
    }
    roles
}

/// The categories of a space, by position.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_categories(connection: &Connection, space: &Space) -> Result<Vec<wire::Category>> {
    let categories = connection
        .prepare_cached(
            "SELECT id, name, position, created_at FROM channel_categories WHERE space_id = ?1 ORDER BY position, id",
        )?
        .query_map([space.id], |row| {
            let id: CategoryId = row.get(0)?;
            Ok(wire::Category {
                id,
                space_id: space.id,
                name: row.get(1)?,
                position: row.get(2)?,
                is_private: space
                    .categories
                    .get(&id)
                    .is_some_and(|overrides| overrides.is_hidden_from_everyone(space.id)),
                created_at: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(categories)
}

/// The channels of a space, by position, without what depends on who reads them.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_channels(connection: &Connection, space: &Space) -> Result<Vec<wire::Channel>> {
    let channels = connection
        .prepare_cached(&format!(
            "{SELECT_CHANNEL} WHERE space_id = ?1 ORDER BY position, id"
        ))?
        .query_map([space.id], |row| read_channel(row, space))?
        .collect::<Result<_, _>>()?;
    Ok(channels)
}

/// One channel of a space.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn load_channel(
    connection: &Connection,
    space: &Space,
    id: ConversationId,
) -> Result<Option<wire::Channel>> {
    let channel = connection
        .prepare_cached(&format!("{SELECT_CHANNEL} WHERE id = ?1 AND space_id = ?2"))?
        .query_row((id, space.id), |row| read_channel(row, space))
        .optional()?;
    Ok(channel)
}

const SELECT_CHANNEL: &str = "SELECT id, name, type = 'voice', topic, position, category_id, voice_bitrate_kbps, created_at FROM channels";

fn read_channel(row: &Row<'_>, space: &Space) -> rusqlite::Result<wire::Channel> {
    let id = row.get(0)?;
    let is_voice: bool = row.get(2)?;
    let overrides = space
        .channels
        .get(&id)
        .map(|channel| &channel.overrides.channel);

    Ok(wire::Channel {
        id,
        space_id: space.id,
        name: row.get(1)?,
        kind: if is_voice {
            wire::ChannelKind::Voice
        } else {
            wire::ChannelKind::Text
        },
        topic: row.get(3)?,
        position: row.get(4)?,
        category_id: row.get(5)?,
        is_private: overrides.is_some_and(|overrides| overrides.is_hidden_from_everyone(space.id)),
        voice_bitrate_kbps: if is_voice { Some(row.get(6)?) } else { None },
        created_at: row.get(7)?,
        last_message_id: None,
        my_permissions: None,
    })
}

/// The newest message a person wrote in a channel.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn last_message(connection: &Connection, id: ConversationId) -> Result<Option<MessageId>> {
    let id = connection
        .prepare_cached(
            "SELECT id FROM messages WHERE conversation_id = ?1 AND type = 'user' ORDER BY id DESC LIMIT 1",
        )?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(id)
}

/// Everybody in a space with their roles. `only` one of them, if given.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_members(
    connection: &Connection,
    presence: &Presence,
    id: SpaceId,
    roles: &[wire::Role],
    only: Option<UserId>,
) -> Result<Vec<wire::Member>> {
    let mut assigned: HashMap<UserId, Vec<RoleId>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT user_id, role_id FROM member_roles WHERE space_id = ?1 AND (?2 IS NULL OR user_id = ?2)",
    )?;
    let mut rows = statement.query((id, only))?;
    while let Some(row) = rows.next()? {
        assigned.entry(row.get(0)?).or_default().push(row.get(1)?);
    }

    let members = connection
        .prepare_cached(&format!(
            "SELECT {PROFILE_COLUMNS}, space_members.nickname, space_members.joined_at \
             FROM space_members JOIN users ON users.id = space_members.user_id \
             WHERE space_members.space_id = ?1 AND (?2 IS NULL OR users.id = ?2) ORDER BY users.id"
        ))?
        .query_map((id, only), |row| {
            let profile = ProfileRow::read(row, 0)?;
            let own = assigned.get(&profile.id()).map_or(&[][..], |own| own);
            Ok(wire::Member {
                space_id: id,
                user_id: profile.id(),
                nickname: row.get(PROFILE_WIDTH)?,
                joined_at: row.get(PROFILE_WIDTH + 1)?,
                roles: roles
                    .iter()
                    .filter(|role| own.contains(&role.id))
                    .cloned()
                    .collect(),
                user: profile.view(presence),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(members)
}

/// A space as somebody sees it: only the channels they can, and what they may do.
///
/// # Errors
///
/// Fails if something of it cannot be read.
pub fn full_space(
    connection: &Connection,
    presence: &Presence,
    space: &Space,
    user_id: UserId,
    is_admin: bool,
) -> Result<Option<wire::FullSpace>> {
    let Some(base) = load_space(connection, space.id)? else {
        return Ok(None);
    };

    let my_permissions = space.permissions(user_id, is_admin);
    let mut channels = load_channels(connection, space)?;
    for channel in &mut channels {
        channel.my_permissions = Some(space.permissions_in(channel.id, user_id, is_admin));
    }
    channels.retain(|channel| {
        channel
            .my_permissions
            .is_some_and(|own| own.allows(Permissions::VIEW_CHANNEL))
    });
    for channel in &mut channels {
        channel.last_message_id = Some(last_message(connection, channel.id)?);
    }

    let roles = load_roles(connection, space.id)?;
    Ok(Some(wire::FullSpace {
        space: base,
        channels,
        categories: load_categories(connection, space)?,
        members: load_members(connection, presence, space.id, &roles, None)?,
        roles: roles_for(roles, space, my_permissions),
        my_permissions,
    }))
}
