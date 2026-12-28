//! Who outranks whom in a space.

use crate::ids::{RoleId, SpaceId};

/// Where a role stands: higher is more senior, and 0 is the role everybody has.
pub type RolePosition = i64;

/// What somebody is in a space, apart from their roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// Owns the space: above every role, and nobody acts on them. Also when
    /// they administer the instance.
    Owner,
    /// Administers the instance: acts like the owner, but others may act on them.
    InstanceAdmin,
    /// Ranked by their roles alone.
    Member,
}

/// Where somebody stands in the role hierarchy of a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HierarchyStanding {
    /// What they are in the space.
    pub authority: Authority,
    /// Their highest role, from [`top_role_position`].
    pub top_position: RolePosition,
}

impl HierarchyStanding {
    /// Whether they may kick, ban, mute, deafen, move or disconnect `target`.
    #[must_use]
    pub fn can_act_on(self, target: Self) -> bool {
        match (self.authority, target.authority) {
            (_, Authority::Owner) => false,
            (Authority::Owner | Authority::InstanceAdmin, _) => true,
            (Authority::Member, _) => self.top_position > target.top_position,
        }
    }

    /// Whether they may change their own roles.
    ///
    /// Only the owner, whose permissions do not depend on roles: anyone else
    /// could raise themselves.
    #[must_use]
    pub fn can_edit_own_roles(self) -> bool {
        self.authority == Authority::Owner
    }

    /// Whether they may change the roles of `target`, somebody else.
    ///
    /// Which roles is decided for each one by [`can_manage_role_at`](Self::can_manage_role_at).
    /// The owner's only name and colour them, so they are open to anyone who
    /// may manage roles.
    #[must_use]
    pub fn can_edit_roles_of(self, target: Self) -> bool {
        target.authority == Authority::Owner || self.can_act_on(target)
    }

    /// Whether they may create, change, assign or move a role at `position`.
    #[must_use]
    pub fn can_manage_role_at(self, position: RolePosition) -> bool {
        self.authority != Authority::Member || position < self.top_position
    }
}

/// The highest position among `(role, position)` pairs, without the role everybody has.
#[must_use]
pub fn top_role_position(
    roles: impl IntoIterator<Item = (RoleId, RolePosition)>,
    space_id: SpaceId,
) -> RolePosition {
    roles
        .into_iter()
        .filter(|(role_id, _)| *role_id != space_id.everyone_role())
        .map(|(_, position)| position)
        .fold(0, RolePosition::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: SpaceId = SpaceId::new(1);

    fn member(top_position: RolePosition) -> HierarchyStanding {
        HierarchyStanding {
            authority: Authority::Member,
            top_position,
        }
    }

    #[test]
    fn can_act_on_refuses_an_equal_rank() {
        assert!(!member(3).can_act_on(member(3)));
    }

    #[test]
    fn can_manage_role_at_refuses_ones_own_top_role() {
        assert!(!member(3).can_manage_role_at(3));
    }

    #[test]
    fn top_role_position_leaves_out_the_role_everybody_has() {
        assert_eq!(
            top_role_position([(SPACE.everyone_role(), 9), (RoleId::new(2), 2)], SPACE),
            2
        );
    }

    #[test]
    fn top_role_position_is_zero_without_roles() {
        assert_eq!(top_role_position([], SPACE), 0);
    }
}
