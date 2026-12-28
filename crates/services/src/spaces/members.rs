//! What is set for a member of a space: their roles and their name there.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Deserialize;
use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::{Permissions, check_role_change},
};
use veyvox_protocol::{ErrorCode, Member, Patch, ServerEvent};
use veyvox_store::{Write, rusqlite::Connection};

use super::{
    access::{existing, unheld},
    membership::load_member,
    names::{invalid, nickname},
    roles::not_in_space,
};
use crate::{App, Failure, Result, facts::Space, hub::Audience};

/// `PATCH /spaces/:id/members/:id`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeMember {
    /// All their roles from now on. The managed role of a bot stays, named or not.
    pub role_ids: Option<Vec<String>>,
    /// What they are called in this space. `null` or blank: as everywhere else.
    pub nickname: Patch<String>,
}

/// Which way one role goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleStep {
    /// The member gets it.
    Give,
    /// The member loses it.
    Take,
}

impl App {
    /// Changes the roles of a member, their nickname or both, and all of it or nothing.
    ///
    /// # Errors
    ///
    /// Refuses roles without `MANAGE_ROLES`, a nickname of somebody else without
    /// `MANAGE_SPACE`, and whatever reaches above the rank or the permissions of
    /// whoever asks.
    pub async fn change_member(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        target: UserId,
        change: ChangeMember,
    ) -> Result<Member> {
        if change.role_ids.is_none() && !change.nickname.is_change() {
            return Err(invalid("roleIds"));
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = existing(write, space_id)?;
                let roles = change
                    .role_ids
                    .map(|sent| app.check_role_set(write, &space, user_id, target, &sent))
                    .transpose()?;
                let nickname = change
                    .nickname
                    .change()
                    .map(|sent| app.check_nickname(write, &space, user_id, target, sent.as_deref()))
                    .transpose()?;
                if !space.members.contains_key(&target) {
                    return Err(ErrorCode::MemberNotFound.into());
                }

                if let Some(roles) = roles {
                    app.store_roles(write, space_id, target, roles)?;
                }
                if let Some(nickname) = nickname {
                    write.execute(
                        "UPDATE space_members SET nickname = ?3 WHERE space_id = ?1 AND user_id = ?2",
                        (space_id, target, nickname),
                    )?;
                }

                let member = load_member(write, &app.presence, space_id, target)?;
                let event = ServerEvent::MemberUpdated { space_id, member: member.clone() };
                app.announce(write, Audience::Space(space_id), event);
                Ok::<_, Failure>(member)
            })
            .await
    }

    /// Gives a member one role, or takes it.
    ///
    /// # Errors
    ///
    /// Refuses under the same rules as [`App::change_member`].
    pub async fn step_role(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        target: UserId,
        role: String,
        step: RoleStep,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_in(write, user_id, space_id, Permissions::MANAGE_ROLES)?;
                if target == user_id && space.owner_id != user_id {
                    return Err(ErrorCode::CannotChangeOwnRoles.into());
                }
                if !space.members.contains_key(&target) {
                    return Err(ErrorCode::MemberNotFound.into());
                }
                let managed = load_managed(write, space_id)?;
                let role_id = check_role(&space, &managed, target, &role)?;
                if step == RoleStep::Take && managed.contains_key(&role_id) {
                    return Err(ErrorCode::RoleManagedByBot.into());
                }
                app.check_rank(write, &space, user_id, target, [role_id])?;

                let mut roles: BTreeSet<_> = space.roles_of(target).iter().copied().collect();
                match step {
                    RoleStep::Give => {
                        app.check_grant(&space, user_id, role_id)?;
                        roles.insert(role_id);
                    }
                    RoleStep::Take => {
                        roles.remove(&role_id);
                    }
                }
                app.store_roles(write, space_id, target, roles)
            })
            .await
    }

    /// The roles a member is going to have, if `user_id` may give and take what is
    /// different.
    fn check_role_set(
        &self,
        write: &Connection,
        space: &Space,
        user_id: UserId,
        target: UserId,
        sent: &[String],
    ) -> Result<BTreeSet<RoleId>> {
        self.need(space, user_id, Permissions::MANAGE_ROLES)?;
        if target == user_id && space.owner_id != user_id {
            return Err(ErrorCode::CannotChangeOwnRoles.into());
        }
        let mut seen = HashSet::new();
        if !sent.iter().all(|role| seen.insert(role)) {
            return Err(ErrorCode::RoleIdsInvalid.into());
        }

        let managed = load_managed(write, space.id)?;
        let mut new = sent
            .iter()
            .map(|role| check_role(space, &managed, target, role))
            .collect::<Result<BTreeSet<_>>>()?;
        new.extend(
            managed
                .iter()
                .filter(|(_, bot)| **bot == target)
                .map(|(role_id, _)| *role_id),
        );

        let old: BTreeSet<_> = space.roles_of(target).iter().copied().collect();
        self.check_rank(
            write,
            space,
            user_id,
            target,
            new.symmetric_difference(&old).copied(),
        )?;
        for added in new.difference(&old) {
            self.check_grant(space, user_id, *added)?;
        }
        Ok(new)
    }

    /// Whether `user_id` ranks above `target` and above each role that changes hands.
    /// Roles of the owner only name and colour them, so they are open to everybody who
    /// manages roles.
    fn check_rank(
        &self,
        write: &Connection,
        space: &Space,
        user_id: UserId,
        target: UserId,
        changed: impl IntoIterator<Item = RoleId>,
    ) -> Result<()> {
        let own = self.standing_of(write, space, user_id)?;
        let may_change_member = if target == user_id {
            own.can_edit_own_roles()
        } else {
            own.can_edit_roles_of(self.standing_of(write, space, target)?)
        };
        let may_change_role = |id| {
            let position = space.roles.get(&id).map_or(0, |role| role.position);
            own.can_manage_role_at(position)
        };

        if may_change_member && changed.into_iter().all(may_change_role) {
            Ok(())
        } else {
            Err(ErrorCode::RoleHierarchy.into())
        }
    }

    /// A role gives what it allows, so whoever gives it needs to have all of that.
    fn check_grant(&self, space: &Space, user_id: UserId, role_id: RoleId) -> Result<()> {
        let own = self.permissions_of(space, user_id);
        let given = space
            .roles
            .get(&role_id)
            .map_or(Permissions::empty(), |role| role.permissions);
        Ok(check_role_change(own, Permissions::empty(), given).map_err(unheld)?)
    }

    /// The nickname as it is stored, if `user_id` may set it. Everybody chooses their
    /// own; nobody else that of the owner.
    fn check_nickname(
        &self,
        write: &Connection,
        space: &Space,
        user_id: UserId,
        target: UserId,
        sent: Option<&str>,
    ) -> Result<Option<String>> {
        if target != user_id {
            self.need(space, user_id, Permissions::MANAGE_SPACE)?;
            if target == space.owner_id {
                return Err(ErrorCode::SpaceOwnerOnly.into());
            }
            let own = self.standing_of(write, space, user_id)?;
            if !own.can_act_on(self.standing_of(write, space, target)?) {
                return Err(ErrorCode::RoleHierarchy.into());
            }
        }
        nickname(sent)
    }

    fn store_roles(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        target: UserId,
        roles: BTreeSet<RoleId>,
    ) -> Result<()> {
        write.execute(
            "DELETE FROM member_roles WHERE space_id = ?1 AND user_id = ?2",
            (space_id, target),
        )?;
        for role_id in &roles {
            write.execute(
                "INSERT INTO member_roles (space_id, user_id, role_id) VALUES (?1, ?2, ?3)",
                (space_id, target, role_id),
            )?;
        }

        let roles = roles.into_iter().collect();
        self.facts.set_member(write, space_id, target, Some(roles));
        self.announce_access(write, space_id);
        Ok(())
    }
}

/// The role with this id, if it can be one of `target`.
fn check_role(
    space: &Space,
    managed: &HashMap<RoleId, UserId>,
    target: UserId,
    sent: &str,
) -> Result<RoleId> {
    let role_id = sent
        .parse()
        .ok()
        .filter(|id| space.roles.contains_key(id))
        .ok_or_else(|| not_in_space(sent))?;
    if role_id == space.id.everyone_role() {
        return Err(ErrorCode::EveryoneRoleNotAssignable.into());
    }
    if managed.get(&role_id).is_some_and(|bot| *bot != target) {
        return Err(ErrorCode::RoleManagedByBot.into());
    }
    Ok(role_id)
}

/// The roles of a space that belong to a bot, and to which.
fn load_managed(connection: &Connection, space_id: SpaceId) -> Result<HashMap<RoleId, UserId>> {
    let managed = connection
        .prepare_cached(
            "SELECT id, managed_bot_id FROM roles WHERE space_id = ?1 AND managed_bot_id IS NOT NULL",
        )?
        .query_map([space_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(managed)
}
