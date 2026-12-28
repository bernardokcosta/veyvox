//! The roles of a space: creating, changing and deleting them.

use serde::Deserialize;
use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::{HierarchyStanding, Permissions, check_role_change, role_version},
};
use veyvox_protocol::{ErrorCode, Role};
use veyvox_store::{
    Write,
    rusqlite::{Connection, params},
};

use super::{
    access::{existing, unheld},
    names::{invalid, role_color, role_name},
    role_order::{Side, load_order, move_to, position_next_to, renumber, store_order},
    view::{DEFAULT_ROLE_COLOR, load_roles, roles_for},
};
use crate::{App, Failure, Refusal, Result, clock, facts::Space};

const DEFAULT_NAME: &str = "new role";
/// Where a new role comes: right above the one everybody has.
const BOTTOM: i64 = 1;

/// `POST /spaces/:id/roles`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateRole {
    pub name: Option<String>,
    pub color: Option<String>,
    /// Without them: what everybody in a new space may do, as far as whoever creates
    /// the role may.
    pub permissions: Option<String>,
    pub mentionable: Option<bool>,
    pub hoisted: Option<bool>,
}

/// `PATCH /spaces/:id/roles/:id`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeRole {
    pub name: Option<String>,
    pub color: Option<String>,
    /// From 1, right above the role everybody has. The others make room.
    pub position: Option<i64>,
    /// The role it goes right above, whatever `position` says: that can be from a list
    /// that is out of date.
    pub above: Option<String>,
    /// The same, right below.
    pub below: Option<String>,
    pub permissions: Option<String>,
    /// The version of the permissions the change started from.
    pub permissions_version: Option<String>,
    pub mentionable: Option<bool>,
    pub hoisted: Option<bool>,
}

impl ChangeRole {
    const fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.color.is_none()
            && self.position.is_none()
            && self.above.is_none()
            && self.below.is_none()
            && self.permissions.is_none()
            && self.mentionable.is_none()
            && self.hoisted.is_none()
    }
}

/// A change that is all right, with what is to be stored.
struct CheckedChange {
    name: Option<String>,
    color: Option<String>,
    permissions: Option<Permissions>,
    mentionable: Option<bool>,
    hoisted: Option<bool>,
    /// All roles in their new order, if it is another one.
    order: Option<Vec<RoleId>>,
}

impl App {
    /// Creates a role at the bottom of the hierarchy.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_ROLES`, a name that is taken, and permissions the
    /// creator does not have.
    pub async fn create_role(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        request: CreateRole,
    ) -> Result<Role> {
        let name = role_name(request.name.as_deref().unwrap_or_default())?;
        let name = if name.is_empty() {
            DEFAULT_NAME.to_owned()
        } else {
            name
        };
        let color = role_color(request.color.unwrap_or_default())?;
        let color = if color.is_empty() {
            DEFAULT_ROLE_COLOR.to_owned()
        } else {
            color
        };
        let wanted = request.permissions.as_deref().map(parse).transpose()?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_in(write, user_id, space_id, Permissions::MANAGE_ROLES)?;
                let own = app.permissions_of(&space, user_id);
                let permissions = wanted.unwrap_or(Permissions::DEFAULT_EVERYONE & own);
                check_role_change(own, Permissions::empty(), permissions).map_err(unheld)?;
                if is_name_taken(write, space_id, &name, None)? {
                    return Err(ErrorCode::RoleNameTaken.into());
                }
                if !app.standing_of(write, &space, user_id)?.can_manage_role_at(BOTTOM) {
                    return Err(ErrorCode::RoleHierarchy.into());
                }

                let role_id = app.ids.next(RoleId::new);
                write.execute(
                    "INSERT INTO roles (id, space_id, name, color, position, permissions, mentionable, hoisted, created_at) \
                     VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8)",
                    params![
                        role_id,
                        space_id,
                        name,
                        color,
                        permissions,
                        request.mentionable.unwrap_or_default(),
                        request.hoisted.unwrap_or_default(),
                        clock::now()
                    ],
                )?;
                renumber(write, space_id)?;
                app.publish_roles(write, space_id)?;
                app.role_view(write, user_id, space_id, role_id)
            })
            .await
    }

    /// Changes a role, all of what was asked or nothing. Moving it moves the others.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_ROLES`, a role that does not rank below, permissions the
    /// editor does not have, and permissions that somebody else changed meanwhile.
    pub async fn change_role(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        role_id: RoleId,
        change: ChangeRole,
    ) -> Result<Role> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_in(write, user_id, space_id, Permissions::MANAGE_ROLES)?;
                let own = app.permissions_of(&space, user_id);
                let standing = app.standing_of(write, &space, user_id)?;
                let change = change.check(write, &space, role_id, own, standing)?;

                write.execute(
                    "UPDATE roles SET name = coalesce(?2, name), color = coalesce(?3, color), \
                     permissions = coalesce(?4, permissions), mentionable = coalesce(?5, mentionable), \
                     hoisted = coalesce(?6, hoisted) WHERE id = ?1",
                    params![role_id, change.name, change.color, change.permissions, change.mentionable, change.hoisted],
                )?;
                if let Some(order) = change.order {
                    store_order(write, &order)?;
                }
                app.publish_roles(write, space_id)?;
                app.role_view(write, user_id, space_id, role_id)
            })
            .await
    }

    /// Deletes a role and the overrides for it.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_ROLES`, the role everybody has, the one of a bot, one
    /// that does not rank below, and one with permissions the editor does not have.
    pub async fn delete_role(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        role_id: RoleId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_in(write, user_id, space_id, Permissions::MANAGE_ROLES)?;
                if role_id == space_id.everyone_role() {
                    return Err(ErrorCode::EveryoneRoleNotDeletable.into());
                }
                let role = space
                    .roles
                    .get(&role_id)
                    .ok_or_else(|| not_in_space(&role_id.to_string()))?;
                if manager_of(write, role_id)?.is_some() {
                    return Err(ErrorCode::RoleManagedByBot.into());
                }
                if !app
                    .standing_of(write, &space, user_id)?
                    .can_manage_role_at(role.position)
                {
                    return Err(ErrorCode::RoleHierarchy.into());
                }
                let own = app.permissions_of(&space, user_id);
                check_role_change(own, role.permissions, Permissions::empty()).map_err(unheld)?;

                delete_role_rows(write, space_id, role_id)?;
                app.publish_roles(write, space_id)
            })
            .await
    }

    /// Lets everybody have the roles as they are now.
    fn publish_roles(&self, write: &mut Write<'_>, space_id: SpaceId) -> Result<()> {
        self.facts.refresh_space(write, space_id)?;
        self.announce_access(write, space_id);
        Ok(())
    }

    /// A role as `user_id` sees it now: they may have taken from themselves what lets
    /// them see what it allows.
    fn role_view(
        &self,
        write: &Connection,
        user_id: UserId,
        space_id: SpaceId,
        role_id: RoleId,
    ) -> Result<Role> {
        let space = existing(write, space_id)?;
        let own = self.permissions_of(&space, user_id);
        roles_for(load_roles(write, space_id)?, &space, own)
            .into_iter()
            .find(|role| role.id == role_id)
            .ok_or_else(|| not_in_space(&role_id.to_string()))
    }
}

impl ChangeRole {
    /// Checks everything before anything is stored, for somebody who holds `own` in
    /// the space and has this `standing`.
    fn check(
        self,
        write: &Connection,
        space: &Space,
        role_id: RoleId,
        own: Permissions,
        standing: HierarchyStanding,
    ) -> Result<CheckedChange> {
        let is_everyone = role_id == space.id.everyone_role();
        let role = space
            .roles
            .get(&role_id)
            .ok_or_else(|| not_in_space(&role_id.to_string()))?;
        if !standing.can_manage_role_at(role.position) {
            return Err(ErrorCode::RoleHierarchy.into());
        }
        if self.is_empty() {
            return Err(ErrorCode::NoFieldsToUpdate.into());
        }

        let order = self.new_order(write, space, role_id, standing)?;
        let name = self.name.as_deref().map(role_name).transpose()?;
        if let Some(name) = &name {
            if name.is_empty() {
                return Err(ErrorCode::RoleNameRequired.into());
            }
            if is_name_taken(write, space.id, name, Some(role_id))? {
                return Err(ErrorCode::RoleNameTaken.into());
            }
        }
        if is_everyone && self.mentionable == Some(true) {
            return Err(ErrorCode::EveryoneRoleNotMentionable.into());
        }
        if is_everyone && self.hoisted == Some(true) {
            return Err(ErrorCode::EveryoneRoleNotHoistable.into());
        }

        let permissions = self.permissions.as_deref().map(parse).transpose()?;
        if let Some(permissions) = permissions {
            if let Some(version) = &self.permissions_version
                && *version != role_version(role.permissions)
            {
                return Err(ErrorCode::RolePermissionsConflict.into());
            }
            check_role_change(own, role.permissions, permissions).map_err(unheld)?;
        }

        Ok(CheckedChange {
            name,
            color: self.color.map(role_color).transpose()?,
            permissions,
            mentionable: self.mentionable,
            hoisted: self.hoisted,
            order,
        })
    }

    /// The order of all roles after the move that is asked for.
    fn new_order(
        &self,
        write: &Connection,
        space: &Space,
        role_id: RoleId,
        standing: HierarchyStanding,
    ) -> Result<Option<Vec<RoleId>>> {
        let everyone = space.id.everyone_role();
        let anchor = match (&self.above, &self.below) {
            (Some(_), Some(_)) => return Err(invalid("above")),
            (Some(anchor), None) => Some((anchor, Side::Above)),
            (None, Some(anchor)) => Some((anchor, Side::Below)),
            (None, None) => None,
        };
        if anchor.is_none() && self.position.is_none() {
            return Ok(None);
        }
        if role_id == everyone {
            return Err(invalid("position"));
        }

        let mut order = load_order(write, space.id)?;
        let position = if let Some((anchor, side)) = anchor {
            let anchor_id = anchor
                .parse()
                .ok()
                .filter(|id| space.roles.contains_key(id))
                .ok_or_else(|| not_in_space(anchor))?;
            position_next_to(&order, role_id, anchor_id, side, everyone)
        } else {
            self.position
                .and_then(|position| usize::try_from(position).ok())
                .filter(|position| *position > 0)
        }
        .ok_or_else(|| invalid("position"))?;
        if !standing.can_manage_role_at(i64::try_from(position).unwrap_or(i64::MAX)) {
            return Err(ErrorCode::RoleHierarchy.into());
        }

        move_to(&mut order, role_id, position);
        Ok(Some(order))
    }
}

/// The refusal of a role that is of another space, or of none.
pub(super) fn not_in_space(role_id: &str) -> Failure {
    Refusal::new(ErrorCode::RoleNotInSpace)
        .with("roleId", role_id)
        .into()
}

/// The bot a role belongs to.
fn manager_of(connection: &Connection, role_id: RoleId) -> Result<Option<UserId>> {
    let bot = connection
        .prepare_cached("SELECT managed_bot_id FROM roles WHERE id = ?1")?
        .query_row([role_id], |row| row.get(0))?;
    Ok(bot)
}

/// Whether another role of the space is called this, in small or capital letters.
pub(super) fn is_name_taken(
    connection: &Connection,
    space_id: SpaceId,
    name: &str,
    except: Option<RoleId>,
) -> Result<bool> {
    let is_taken = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM roles WHERE space_id = ?1 AND name = ?2 COLLATE NOCASE AND id IS NOT ?3)",
        )?
        .query_row((space_id, name, except), |row| row.get(0))?;
    Ok(is_taken)
}

/// Deletes a role with the overrides for it, which do not go by themselves, and closes
/// the gap it leaves. Whoever had it loses it.
pub(super) fn delete_role_rows(
    connection: &Connection,
    space_id: SpaceId,
    role_id: RoleId,
) -> Result<()> {
    for sql in [
        "DELETE FROM channel_overrides WHERE target_type = 'role' AND target_id = ?1",
        "DELETE FROM category_overrides WHERE target_type = 'role' AND target_id = ?1",
        "DELETE FROM roles WHERE id = ?1",
    ] {
        connection.execute(sql, [role_id])?;
    }
    renumber(connection, space_id)
}

fn parse(permissions: &str) -> Result<Permissions> {
    Permissions::parse_wire(permissions).map_err(|_| ErrorCode::PermissionsInvalid.into())
}
