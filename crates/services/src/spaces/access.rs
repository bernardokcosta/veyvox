//! Who may do what in a space while it changes.

use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::{HeldBitsRefusal, HierarchyStanding, Permissions, top_role_position},
};
use veyvox_protocol::{ErrorCode, ServerEvent};
use veyvox_store::{Write, rusqlite::Connection};

use crate::{
    App, Refusal, Result,
    facts::{Facts, Space},
    hub::Audience,
};

impl App {
    /// The space as `write` sees it, for somebody who may do all of `needed` there.
    /// Two changes of who may do what cannot miss each other like this.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `missing_permission`.
    pub(crate) fn space_in(
        &self,
        write: &Connection,
        user_id: UserId,
        space_id: SpaceId,
        needed: Permissions,
    ) -> Result<Space> {
        let space = existing(write, space_id)?;
        self.need(&space, user_id, needed)?;
        Ok(space)
    }

    /// Refuses with `missing_permission` whoever may not do all of `needed`.
    pub(super) fn need(&self, space: &Space, user_id: UserId, needed: Permissions) -> Result<()> {
        if self.permissions_of(space, user_id).allows(needed) {
            Ok(())
        } else {
            Err(Refusal::missing(needed).into())
        }
    }

    pub(super) fn permissions_of(&self, space: &Space, user_id: UserId) -> Permissions {
        space.permissions(user_id, self.facts.is_admin(user_id))
    }

    /// Where somebody stands in the space. Roles wait for a person who left, and they
    /// still have that rank when somebody wants to act on them.
    pub(super) fn standing_of(
        &self,
        write: &Connection,
        space: &Space,
        user_id: UserId,
    ) -> Result<HierarchyStanding> {
        let standing = space.standing(user_id, self.facts.is_admin(user_id));
        if space.members.contains_key(&user_id) {
            return Ok(standing);
        }

        let kept = kept_roles(write, space.id, user_id)?;
        let positions = kept
            .iter()
            .filter_map(|id| space.roles.get(id).map(|role| (*id, role.position)));
        Ok(HierarchyStanding {
            top_position: top_role_position(positions, space.id),
            ..standing
        })
    }

    /// Tells everybody in the space to look again at what they may do and see there.
    /// The facts have to be changed before.
    pub(crate) fn announce_access(&self, write: &mut Write<'_>, space_id: SpaceId) {
        self.announce(
            write,
            Audience::Space(space_id),
            ServerEvent::SpaceAccessChanged { space_id },
        );
        self.check_voice(write, space_id);
    }

    /// Lets the calls follow a change once it is stored.
    pub(super) fn check_voice(&self, write: &mut Write<'_>, space_id: SpaceId) {
        let app = self.clone();
        write.after_commit(move || app.voice_access_changed(space_id));
    }
}

/// The space as `connection` sees it.
///
/// # Errors
///
/// Refuses with `space_not_found`.
pub(super) fn existing(connection: &Connection, space_id: SpaceId) -> Result<Space> {
    Facts::read_space(connection, space_id)?.ok_or_else(|| ErrorCode::SpaceNotFound.into())
}

/// The roles somebody has in the space, or had when they left it.
pub(super) fn kept_roles(
    connection: &Connection,
    space_id: SpaceId,
    user_id: UserId,
) -> Result<Vec<RoleId>> {
    let roles = connection
        .prepare_cached(
            "SELECT role_id FROM member_roles WHERE space_id = ?1 AND user_id = ?2 AND role_id <> ?1",
        )?
        .query_map((space_id, user_id), |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(roles)
}

/// The error for a permission somebody does not have and wants to switch.
pub(crate) const fn unheld(refusal: HeldBitsRefusal) -> ErrorCode {
    match refusal {
        HeldBitsRefusal::Grant => ErrorCode::CannotGrantUnownedPermissions,
        HeldBitsRefusal::Deny => ErrorCode::CannotDenyUnownedPermissions,
        HeldBitsRefusal::Change => ErrorCode::CannotChangeUnownedPermissions,
    }
}
