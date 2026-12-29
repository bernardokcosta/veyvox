//! Who may do what with whom in a space. The server decides; this is what a client shows.

use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::{
        Authority, HierarchyStanding, Permissions, check_role_change, top_role_position,
    },
};
use veyvox_protocol::Role;

use super::{World, spaces::JoinedSpace};

/// Why one can neither give nor take a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoleLock {
    /// It belongs to a bot, and comes and goes with it.
    Managed,
    /// It ranks as high as one's own, or higher.
    Rank,
    /// It allows something one is not allowed. Who has it already can lose it.
    Unheld,
}

impl JoinedSpace {
    /// Every role as it ranks, highest first. The one that everybody has is last.
    #[must_use]
    pub fn ranked_roles(&self) -> Vec<&Role> {
        let mut roles: Vec<_> = self.roles.values().collect();
        roles.sort_by_key(|role| (role.is_everyone, std::cmp::Reverse(role.position), role.id));
        roles
    }

    fn standing(&self, id: UserId, is_admin: bool) -> HierarchyStanding {
        let roles = self.members.get(&id).into_iter().flat_map(|it| &it.roles);
        let ranked = roles.filter_map(|id| Some((*id, self.roles.get(id)?.position)));
        HierarchyStanding {
            authority: if self.space.owner_id == id {
                Authority::Owner
            } else if is_admin {
                Authority::InstanceAdmin
            } else {
                Authority::Member
            },
            top_position: top_role_position(ranked, self.id()),
        }
    }
}

impl World {
    /// A role was made or changed here. That the others make room for it follows from the
    /// server.
    pub fn role_saved(&mut self, id: SpaceId, role: Role) {
        if let Some(space) = self.spaces.get_mut(&id) {
            space.roles.insert(role.id, role);
        }
    }

    /// A role was deleted here.
    pub fn role_deleted(&mut self, id: SpaceId, role: RoleId) {
        if let Some(space) = self.spaces.get_mut(&id) {
            space.roles.remove(&role);
        }
    }

    /// Where somebody stands in a space.
    #[must_use]
    pub fn standing(&self, space: &JoinedSpace, id: UserId) -> HierarchyStanding {
        let is_admin = if id == self.me.id {
            self.me.is_admin
        } else {
            self.person(id).is_some_and(|person| person.is_admin)
        };
        space.standing(id, is_admin)
    }

    /// Whether one may kick, ban or mute somebody, as far as ranks go.
    #[must_use]
    pub fn outranks(&self, space: &JoinedSpace, id: UserId) -> bool {
        let own = self.standing(space, self.me.id);
        id != self.me.id && own.can_act_on(self.standing(space, id))
    }

    /// Whether one may change a role, as far as ranks go.
    #[must_use]
    pub fn outranks_role(&self, space: &JoinedSpace, id: RoleId) -> bool {
        let own = self.standing(space, self.me.id);
        let role = space.roles.get(&id);
        role.is_some_and(|role| own.can_manage_role_at(role.position))
    }

    /// Why one cannot give a role to somebody, or take it from them.
    #[must_use]
    pub fn role_lock(&self, space: &JoinedSpace, role: &Role, id: UserId) -> Option<RoleLock> {
        if role.managed_bot_id.is_some() {
            return Some(RoleLock::Managed);
        }
        if !self.outranks_role(space, role.id) {
            return Some(RoleLock::Rank);
        }
        let member = space.members.get(&id);
        let has_it = member.is_some_and(|member| member.roles.contains(&role.id));
        let given = role.permissions.unwrap_or_default();
        let answer = check_role_change(space.my_permissions, Permissions::empty(), given);
        (!has_it && answer.is_err()).then_some(RoleLock::Unheld)
    }

    /// Whether one may change any role of somebody.
    #[must_use]
    pub fn can_change_roles_of(&self, space: &JoinedSpace, id: UserId) -> bool {
        if !space.my_permissions.contains(Permissions::MANAGE_ROLES) {
            return false;
        }
        let own = self.standing(space, self.me.id);
        let mut roles = space.roles.values().filter(|role| !role.is_everyone);
        if !roles.any(|role| own.can_manage_role_at(role.position)) {
            return false;
        }
        if id == self.me.id {
            return own.can_edit_own_roles();
        }
        own.can_edit_roles_of(self.standing(space, id))
    }
}
