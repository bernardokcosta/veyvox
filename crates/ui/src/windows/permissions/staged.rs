//! What somebody changed about overrides and did not save yet.
//!
//! Each change remembers the version of what it began with. The server refuses it if
//! somebody else changed the same meanwhile, so nobody overwrites what they did not see.

use std::collections::BTreeMap;

use veyvox_client::api::{Api, Failure, Scope};
use veyvox_domain::{
    ids::SpaceId,
    permissions::{OverrideRule, OverrideTarget, Permissions, override_version},
};
use veyvox_protocol::{
    ErrorCode,
    channels::{Override, SetOverride},
};

/// Of one channel or category.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Staged(BTreeMap<OverrideTarget, Change>);

#[derive(Debug, Clone, PartialEq)]
struct Change {
    /// Of what was there when this began.
    version: String,
    /// `None`: it is taken away.
    rule: Option<OverrideRule>,
}

/// The rule the server has for somebody.
pub(crate) fn saved(rows: &[Override], target: OverrideTarget) -> Option<OverrideRule> {
    rows.iter()
        .find(|row| OverrideTarget::from(row.target) == target)
        .map(rule_of)
}

const fn rule_of(row: &Override) -> OverrideRule {
    OverrideRule {
        allow: row.allow,
        deny: row.deny,
    }
}

impl Staged {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Everything there will be once this is saved, new ones last.
    pub(crate) fn rows(&self, rows: &[Override]) -> Vec<(OverrideTarget, OverrideRule)> {
        let mut shown = Vec::with_capacity(rows.len() + self.0.len());
        for row in rows {
            let target = row.target.into();
            let rule = match self.0.get(&target) {
                Some(change) => change.rule,
                None => Some(rule_of(row)),
            };
            shown.extend(rule.map(|rule| (target, rule)));
        }
        let new = self.0.iter().filter_map(|(target, change)| {
            let is_new = saved(rows, *target).is_none();
            change.rule.filter(|_| is_new).map(|rule| (*target, rule))
        });
        shown.extend(new);
        shown
    }

    fn version(&self, rows: &[Override], target: OverrideTarget) -> String {
        match self.0.get(&target) {
            Some(change) => change.version.clone(),
            None => override_version(saved(rows, target)),
        }
    }

    /// Changes a rule, or adds an empty one.
    pub(crate) fn set(&mut self, rows: &[Override], target: OverrideTarget, rule: OverrideRule) {
        let version = self.version(rows, target);
        let rule = Some(rule);
        self.0.insert(target, Change { version, rule });
    }

    pub(crate) fn remove(&mut self, rows: &[Override], target: OverrideTarget) {
        let version = self.version(rows, target);
        if saved(rows, target).is_some() {
            self.0.insert(
                target,
                Change {
                    version,
                    rule: None,
                },
            );
        } else {
            self.0.remove(&target);
        }
    }

    /// Whether everybody will see again what is private now.
    pub(crate) fn unhides(&self, rows: &[Override], space: SpaceId) -> bool {
        let everyone = OverrideTarget::Role(space.everyone_role());
        let hides = |rule: OverrideRule| rule.deny.contains(Permissions::VIEW_CHANNEL);
        saved(rows, everyone).is_some_and(hides)
            && !self
                .rows(rows)
                .into_iter()
                .any(|(target, rule)| target == everyone && hides(rule))
    }

    /// Tells the server all of it. That something else was changed by somebody meanwhile is
    /// what to say first of everything that goes wrong.
    pub(crate) async fn save(self, api: &Api, scope: Scope) -> Result<(), Failure> {
        let mut problem = None::<Failure>;
        for (target, change) in self.0 {
            let answer = match change.rule {
                Some(rule) => put(api, scope, target, rule, change.version).await,
                None => api.delete_override(scope, target, &change.version).await,
            };
            if let Err(failure) = answer
                && (problem.is_none() || failure.code() == Some(ErrorCode::OverridesConflict))
            {
                problem = Some(failure);
            }
        }
        problem.map_or(Ok(()), Err)
    }
}

/// Saves one rule. An empty one stays: it shows that somebody meant it.
pub(super) async fn put(
    api: &Api,
    scope: Scope,
    target: OverrideTarget,
    rule: OverrideRule,
    version: String,
) -> Result<(), Failure> {
    let (target_type, target_id) = match target {
        OverrideTarget::Role(id) => ("role", id.to_string()),
        OverrideTarget::Member(id) => ("member", id.to_string()),
    };
    let change = SetOverride {
        target_type: target_type.to_owned(),
        target_id,
        allow: Some(rule.allow.to_string()),
        deny: Some(rule.deny.to_string()),
        version: Some(version),
    };
    api.set_override(scope, &change).await.map(drop)
}

#[cfg(test)]
mod tests {
    use veyvox_domain::ids::{RoleId, UserId};

    use super::*;

    const SPACE: SpaceId = SpaceId::new(1);
    const EVERYONE: OverrideTarget = OverrideTarget::Role(RoleId::new(1));
    const MEMBER: OverrideTarget = OverrideTarget::Member(UserId::new(7));

    fn denying(deny: Permissions) -> OverrideRule {
        OverrideRule {
            deny,
            ..OverrideRule::default()
        }
    }

    fn row(target: OverrideTarget, rule: OverrideRule) -> Override {
        Override {
            channel_id: None,
            category_id: None,
            target: target.into(),
            allow: rule.allow,
            deny: rule.deny,
            version: String::new(),
        }
    }

    fn version_of(staged: &Staged, target: OverrideTarget) -> &str {
        &staged.0[&target].version
    }

    #[test]
    fn a_change_keeps_the_version_it_began_with() {
        let before = [row(EVERYONE, denying(Permissions::SPEAK))];
        let mut staged = Staged::default();
        staged.set(&before, EVERYONE, denying(Permissions::CONNECT));
        // Somebody else saved, and this was loaded again.
        let meanwhile = [row(EVERYONE, denying(Permissions::STREAM))];
        staged.set(&meanwhile, EVERYONE, denying(Permissions::VIEW_CHANNEL));
        assert_eq!(
            version_of(&staged, EVERYONE),
            override_version(Some(denying(Permissions::SPEAK)))
        );
        staged.remove(&meanwhile, EVERYONE);
        staged.set(&meanwhile, EVERYONE, OverrideRule::default());
        assert_eq!(
            version_of(&staged, EVERYONE),
            override_version(Some(denying(Permissions::SPEAK)))
        );
    }

    #[test]
    fn what_was_only_added_here_is_forgotten_when_it_is_removed() {
        let mut staged = Staged::default();
        staged.set(&[], MEMBER, OverrideRule::default());
        assert_eq!(staged.rows(&[]), [(MEMBER, OverrideRule::default())]);
        assert_eq!(version_of(&staged, MEMBER), override_version(None));
        staged.remove(&[], MEMBER);
        assert!(staged.is_empty());
    }

    #[test]
    fn the_list_shows_what_there_will_be() {
        let rows = [
            row(EVERYONE, denying(Permissions::SPEAK)),
            row(MEMBER, denying(Permissions::CONNECT)),
        ];
        let mut staged = Staged::default();
        staged.set(&rows, EVERYONE, denying(Permissions::STREAM));
        staged.remove(&rows, MEMBER);
        assert_eq!(
            staged.rows(&rows),
            [(EVERYONE, denying(Permissions::STREAM))]
        );
    }

    #[test]
    fn a_private_channel_opens_when_the_rule_that_hides_it_goes() {
        let rows = [row(EVERYONE, denying(Permissions::VIEW_CHANNEL))];
        let mut staged = Staged::default();
        assert!(!staged.unhides(&rows, SPACE));
        staged.set(&rows, EVERYONE, denying(Permissions::SPEAK));
        assert!(staged.unhides(&rows, SPACE));
        let still = Permissions::VIEW_CHANNEL | Permissions::SPEAK;
        staged.set(&rows, EVERYONE, denying(still));
        assert!(!staged.unhides(&rows, SPACE));
        staged.remove(&rows, EVERYONE);
        assert!(staged.unhides(&rows, SPACE));
        assert!(!Staged::default().unhides(&[], SPACE));
    }
}
