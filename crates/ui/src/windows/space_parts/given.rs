//! Which roles somebody has in a space, and which of them can be changed.

use std::collections::BTreeSet;

use veyvox_client::world::{World, ranks::RoleLock};
use veyvox_domain::ids::{RoleId, SpaceId, UserId};
use veyvox_protocol::Role;

/// A role that somebody has or could have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Given {
    pub(crate) role: Role,
    pub(crate) has_it: bool,
    /// Why it cannot be changed.
    pub(crate) lock: Option<RoleLock>,
}

/// Every role but the one that everybody has, the highest first. The role of a bot is only
/// there for that bot.
pub(crate) fn given_roles(world: &World, space: SpaceId, user: UserId) -> Vec<Given> {
    let Some(space) = world.space(space) else {
        return Vec::new();
    };
    let member = space.members.get(&user);
    let roles = space.ranked_roles().into_iter();
    roles
        .filter(|role| !role.is_everyone)
        .filter(|role| role.managed_bot_id.is_none_or(|bot| bot == user))
        .map(|role| Given {
            role: role.clone(),
            has_it: member.is_some_and(|member| member.roles.contains(&role.id)),
            lock: world.role_lock(space, role, user),
        })
        .collect()
}

/// Under which key it says why.
pub(crate) const fn lock_reason(lock: RoleLock) -> &'static str {
    match lock {
        RoleLock::Managed => "spaces:settings.members.rolesManagedByBot",
        RoleLock::Rank => "spaces:settings.members.rolesAboveYou",
        RoleLock::Unheld => "spaces:settings.members.rolesUnheld",
    }
}

/// Every reason once.
pub(crate) fn lock_reasons(roles: &[Given]) -> Vec<&'static str> {
    let locks: BTreeSet<_> = roles.iter().filter_map(|given| given.lock).collect();
    locks.into_iter().map(lock_reason).collect()
}

/// The roles somebody has.
pub(crate) fn had(roles: &[Given]) -> BTreeSet<RoleId> {
    let had = roles.iter().filter(|given| given.has_it);
    had.map(|given| given.role.id).collect()
}

/// Other roles for somebody, not saved yet: until there are some, what others change shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Choice(Option<Chosen>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Chosen {
    /// What there was when it began.
    from: BTreeSet<RoleId>,
    to: BTreeSet<RoleId>,
}

impl Choice {
    pub(crate) fn has(&self, given: &Given) -> bool {
        let chosen = self.0.as_ref();
        chosen.map_or(given.has_it, |chosen| chosen.to.contains(&given.role.id))
    }

    /// Gives a role, or takes it.
    pub(crate) fn switch(&mut self, had: BTreeSet<RoleId>, role: RoleId) {
        let mut chosen = self.0.take().unwrap_or_else(|| Chosen {
            from: had.clone(),
            to: had,
        });
        if !chosen.to.remove(&role) {
            chosen.to.insert(role);
        }
        self.0 = Some(chosen).filter(|chosen| chosen.to != chosen.from);
    }

    /// What has to be saved.
    pub(crate) fn roles(&self) -> Option<Vec<String>> {
        let chosen = self.0.as_ref()?;
        Some(chosen.to.iter().map(ToString::to_string).collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn given(id: u64, has_it: bool) -> Given {
        let role = json!({
            "id": id.to_string(), "spaceId": "1", "name": "Team", "color": "#b9bbbe",
            "position": id, "permissions": "0", "isEveryone": false, "mentionable": false,
            "hoisted": false, "createdAt": 0,
        });
        Given {
            role: serde_json::from_value(role).unwrap(),
            has_it,
            lock: None,
        }
    }

    #[test]
    fn a_choice_holds_until_it_is_taken_back() {
        let roles = [given(5, true), given(6, false)];
        let mut choice = Choice::default();
        choice.switch(had(&roles), RoleId::new(6));
        assert!(choice.has(&roles[0]) && choice.has(&roles[1]));
        assert_eq!(choice.roles(), Some(vec!["5".to_owned(), "6".to_owned()]));

        choice.switch(had(&roles), RoleId::new(6));
        assert_eq!(choice, Choice::default());
    }

    #[test]
    fn without_a_choice_the_changes_of_others_show() {
        let choice = Choice::default();
        assert!(choice.has(&given(5, true)));
        assert!(!choice.has(&given(5, false)));
    }

    #[test]
    fn every_reason_is_named_once() {
        let locked = |lock| Given {
            lock: Some(lock),
            ..given(5, false)
        };
        let roles = [
            locked(RoleLock::Unheld),
            locked(RoleLock::Managed),
            locked(RoleLock::Unheld),
            given(6, false),
        ];
        let expected = [
            "spaces:settings.members.rolesManagedByBot",
            "spaces:settings.members.rolesUnheld",
        ];
        assert_eq!(lock_reasons(&roles), expected);
    }
}
