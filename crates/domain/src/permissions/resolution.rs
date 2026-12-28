//! What somebody may do in a space or in one of its channels.

use super::{ChannelOverrides, OverrideRule, Permissions, ScopeOverrides};
use crate::ids::{RoleId, SpaceId, UserId};

/// A role somebody has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssignedRole {
    /// Which role.
    pub id: RoleId,
    /// Its permissions, or `None` when the role is gone. Its overrides still apply then.
    pub permissions: Option<Permissions>,
}

/// Whose permissions are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject<'a> {
    /// The owner of the space.
    Owner,
    /// Somebody who administers the instance, a member of the space or not.
    InstanceAdmin,
    /// An ordinary member.
    Member {
        /// Their account.
        user_id: UserId,
        /// Their roles, without the one everybody has.
        roles: &'a [AssignedRole],
    },
    /// Anyone else. They get nothing, not even what everybody in the space may do.
    Outsider,
}

/// The permissions of `subject` in the space, or in a channel when `overrides` are given.
///
/// The overrides apply in three steps, the category before the channel in each:
/// everyone, the roles of the member together, the member.
///
/// ```
/// use veyvox_domain::ids::{SpaceId, UserId};
/// use veyvox_domain::permissions::{Permissions, Subject, resolve};
///
/// let space = SpaceId::new(1);
/// let everyone = Permissions::DEFAULT_EVERYONE;
/// let member = Subject::Member { user_id: UserId::new(7), roles: &[] };
///
/// assert_eq!(resolve(member, everyone, None, space), everyone);
/// assert_eq!(resolve(Subject::Outsider, everyone, None, space), Permissions::empty());
/// ```
#[must_use]
pub fn resolve(
    subject: Subject<'_>,
    everyone: Permissions,
    overrides: Option<&ChannelOverrides>,
    space_id: SpaceId,
) -> Permissions {
    let (user_id, roles) = match subject {
        Subject::Owner | Subject::InstanceAdmin => return Permissions::all(),
        Subject::Outsider => return Permissions::empty(),
        Subject::Member { user_id, roles } => (user_id, roles),
    };

    let base = roles
        .iter()
        .filter_map(|role| role.permissions)
        .fold(everyone, Permissions::union);

    if base.contains(Permissions::ADMINISTRATOR) {
        return Permissions::all();
    }

    let Some(ChannelOverrides { category, channel }) = overrides else {
        return base;
    };

    let apply = |base: Permissions, rule_of: &dyn Fn(&ScopeOverrides) -> OverrideRule| {
        let inherited = category.as_ref().map_or_default(rule_of);
        rule_of(channel).apply_to(inherited.apply_to(base))
    };

    let base = apply(base, &|scope| {
        scope.role(space_id.everyone_role()).unwrap_or_default()
    });
    let base = apply(base, &|scope| {
        scope.combined_roles(roles.iter().map(|role| role.id))
    });

    apply(base, &|scope| scope.member(user_id).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::super::{OverrideRow, OverrideTarget};
    use super::*;

    const SPACE: SpaceId = SpaceId::new(1);
    const USER: UserId = UserId::new(7);
    const ROLE: RoleId = RoleId::new(2);

    fn role(permissions: Option<Permissions>) -> AssignedRole {
        AssignedRole {
            id: ROLE,
            permissions,
        }
    }

    fn scope(target: OverrideTarget, allow: Permissions, deny: Permissions) -> ScopeOverrides {
        ScopeOverrides::from_iter([OverrideRow {
            target,
            rule: OverrideRule { allow, deny },
        }])
    }

    #[test]
    fn gives_an_administrator_role_everything_despite_overrides() {
        let roles = [role(Some(Permissions::ADMINISTRATOR))];
        let target = OverrideTarget::Member(USER);
        let overrides = ChannelOverrides {
            category: None,
            channel: scope(target, Permissions::empty(), Permissions::all()),
        };

        let resolved = resolve(
            Subject::Member {
                user_id: USER,
                roles: &roles,
            },
            Permissions::empty(),
            Some(&overrides),
            SPACE,
        );

        assert_eq!(resolved, Permissions::all());
    }

    #[test]
    fn lets_the_channel_overrule_its_category() {
        let target = OverrideTarget::Role(SPACE.everyone_role());
        let overrides = ChannelOverrides {
            category: Some(scope(target, Permissions::empty(), Permissions::SPEAK)),
            channel: scope(target, Permissions::SPEAK, Permissions::empty()),
        };

        let resolved = resolve(
            Subject::Member {
                user_id: USER,
                roles: &[],
            },
            Permissions::SPEAK,
            Some(&overrides),
            SPACE,
        );

        assert_eq!(resolved, Permissions::SPEAK);
    }

    #[test]
    fn applies_the_override_of_a_role_that_is_gone() {
        let roles = [role(None)];
        let target = OverrideTarget::Role(ROLE);
        let overrides = ChannelOverrides {
            category: None,
            channel: scope(target, Permissions::STREAM, Permissions::empty()),
        };

        let resolved = resolve(
            Subject::Member {
                user_id: USER,
                roles: &roles,
            },
            Permissions::empty(),
            Some(&overrides),
            SPACE,
        );

        assert_eq!(resolved, Permissions::STREAM);
    }
}
