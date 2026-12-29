//! What a channel or a category changes for a role or a member.

use std::{collections::HashMap, fmt, hash::Hash};

use super::Permissions;
use crate::ids::{RoleId, SpaceId, UserId};

const ROLE_TARGET: &str = "role";
const MEMBER_TARGET: &str = "member";

/// The bits one override switches on and off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverrideRule {
    /// Granted, whatever came before.
    pub allow: Permissions,
    /// Taken away, unless `allow` grants it.
    pub deny: Permissions,
}

impl OverrideRule {
    /// `base` after this override.
    #[must_use]
    pub const fn apply_to(self, base: Permissions) -> Permissions {
        base.difference(self.deny).union(self.allow)
    }

    /// Whether the override changes nothing.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.allow.is_empty() && self.deny.is_empty()
    }

    const fn combined_with(self, other: Self) -> Self {
        Self {
            allow: self.allow.union(other.allow),
            deny: self.deny.union(other.deny),
        }
    }
}

/// Whom an override applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OverrideTarget {
    /// Everyone with the role, which is everybody in the space for [`SpaceId::everyone_role`].
    Role(RoleId),
    /// One member.
    Member(UserId),
}

impl OverrideTarget {
    /// The target of a database row, or `None` for a kind this version does not know.
    #[must_use]
    pub fn from_stored(kind: &str, id: u64) -> Option<Self> {
        match kind {
            ROLE_TARGET => Some(Self::Role(RoleId::new(id))),
            MEMBER_TARGET => Some(Self::Member(UserId::new(id))),
            _ => None,
        }
    }
}

/// `role:<id>` or `member:<id>`.
impl fmt::Display for OverrideTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Role(id) => write!(formatter, "{ROLE_TARGET}:{id}"),
            Self::Member(id) => write!(formatter, "{MEMBER_TARGET}:{id}"),
        }
    }
}

/// One override of a channel or a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverrideRow {
    /// Whom it applies to.
    pub target: OverrideTarget,
    /// What it changes.
    pub rule: OverrideRule,
}

/// All overrides of one channel or one category.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeOverrides {
    roles: HashMap<RoleId, OverrideRule>,
    members: HashMap<UserId, OverrideRule>,
}

impl ScopeOverrides {
    /// Whether these overrides hide the channel or category from everyone in `space_id`.
    ///
    /// That is what makes it private.
    #[must_use]
    pub fn is_hidden_from_everyone(&self, space_id: SpaceId) -> bool {
        self.role(space_id.everyone_role())
            .is_some_and(|rule| rule.deny.contains(Permissions::VIEW_CHANNEL))
    }

    /// Whether a channel with these overrides behaves exactly as its `category` does.
    ///
    /// A target the channel leaves out takes the category's bits, so only what
    /// the channel says differently counts.
    #[must_use]
    pub fn follows(&self, category: &Self) -> bool {
        repeats(&self.roles, &category.roles) && repeats(&self.members, &category.members)
    }

    /// The rule for one target, if there is one.
    #[must_use]
    pub fn get(&self, target: OverrideTarget) -> Option<OverrideRule> {
        match target {
            OverrideTarget::Role(id) => self.role(id),
            OverrideTarget::Member(id) => self.member(id),
        }
    }

    pub(super) fn role(&self, role_id: RoleId) -> Option<OverrideRule> {
        self.roles.get(&role_id).copied()
    }

    pub(super) fn member(&self, user_id: UserId) -> Option<OverrideRule> {
        self.members.get(&user_id).copied()
    }

    /// The overrides of several roles as one: an allow wins over any deny.
    pub(super) fn combined_roles(&self, role_ids: impl Iterator<Item = RoleId>) -> OverrideRule {
        role_ids
            .filter_map(|role_id| self.role(role_id))
            .fold(OverrideRule::default(), OverrideRule::combined_with)
    }

    /// Every override that changes something, in no particular order.
    pub(super) fn effective(&self) -> impl Iterator<Item = OverrideRow> {
        let roles = self
            .roles
            .iter()
            .map(|(id, rule)| (OverrideTarget::Role(*id), *rule));
        let members = self
            .members
            .iter()
            .map(|(id, rule)| (OverrideTarget::Member(*id), *rule));

        roles
            .chain(members)
            .filter(|(_, rule)| !rule.is_empty())
            .map(|(target, rule)| OverrideRow { target, rule })
    }
}

/// A later row for the same target replaces an earlier one.
impl FromIterator<OverrideRow> for ScopeOverrides {
    fn from_iter<T: IntoIterator<Item = OverrideRow>>(rows: T) -> Self {
        let mut scope = Self::default();

        for OverrideRow { target, rule } in rows {
            match target {
                OverrideTarget::Role(id) => scope.roles.insert(id, rule),
                OverrideTarget::Member(id) => scope.members.insert(id, rule),
            };
        }

        scope
    }
}

/// The overrides that apply in a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelOverrides {
    /// Those of its category, for a channel that is in one.
    pub category: Option<ScopeOverrides>,
    /// Its own, applied after the category's.
    pub channel: ScopeOverrides,
}

fn repeats<Id: Eq + Hash>(
    own: &HashMap<Id, OverrideRule>,
    inherited: &HashMap<Id, OverrideRule>,
) -> bool {
    own.iter()
        .filter(|(_, rule)| !rule.is_empty())
        .all(|(id, rule)| inherited.get(id) == Some(rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: SpaceId = SpaceId::new(1);
    const ROLE: RoleId = RoleId::new(2);

    fn row(target: OverrideTarget, allow: Permissions, deny: Permissions) -> OverrideRow {
        OverrideRow {
            target,
            rule: OverrideRule { allow, deny },
        }
    }

    #[test]
    fn apply_to_lets_allow_win_over_deny() {
        let rule = OverrideRule {
            allow: Permissions::SPEAK,
            deny: Permissions::SPEAK,
        };

        assert_eq!(rule.apply_to(Permissions::empty()), Permissions::SPEAK);
    }

    #[test]
    fn from_stored_ignores_an_unknown_kind() {
        assert_eq!(OverrideTarget::from_stored("bot", 1), None);
    }

    #[test]
    fn is_hidden_from_everyone_when_the_everyone_role_may_not_see_it() {
        let target = OverrideTarget::Role(SPACE.everyone_role());
        let scope = ScopeOverrides::from_iter([row(
            target,
            Permissions::empty(),
            Permissions::VIEW_CHANNEL,
        )]);

        assert!(scope.is_hidden_from_everyone(SPACE));
    }

    #[test]
    fn is_not_hidden_from_everyone_by_a_member_with_the_id_of_the_space() {
        let target = OverrideTarget::Member(UserId::new(SPACE.get()));
        let scope = ScopeOverrides::from_iter([row(
            target,
            Permissions::empty(),
            Permissions::VIEW_CHANNEL,
        )]);

        assert!(!scope.is_hidden_from_everyone(SPACE));
    }

    #[test]
    fn a_later_row_replaces_an_earlier_one_for_the_same_target() {
        let target = OverrideTarget::Role(ROLE);
        let scope = ScopeOverrides::from_iter([
            row(target, Permissions::SPEAK, Permissions::empty()),
            row(target, Permissions::STREAM, Permissions::empty()),
        ]);

        assert_eq!(
            scope.role(ROLE).map(|rule| rule.allow),
            Some(Permissions::STREAM)
        );
    }

    #[test]
    fn follows_ignores_an_override_that_changes_nothing() {
        let target = OverrideTarget::Role(ROLE);
        let channel =
            ScopeOverrides::from_iter([row(target, Permissions::empty(), Permissions::empty())]);

        assert!(channel.follows(&ScopeOverrides::default()));
    }
}
