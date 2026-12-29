//! The overrides of one channel or category, as the server has them.

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Failure, Scope};
use veyvox_domain::{
    ids::SpaceId,
    permissions::{
        OverrideRow, OverrideRule, OverrideTarget, Permissions, ScopeOverrides, override_version,
    },
};
use veyvox_protocol::channels::Override;

use super::staged::{put, saved};
use crate::account::{Account, use_api};

/// One list for a whole window, so that no part of it shows what another part changed.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Overrides {
    api: Account,
    scope: Memo<Option<Scope>>,
    rows: Signal<Option<Vec<Override>>>,
    problem: Signal<Option<Failure>>,
    /// How often it was asked for: only the latest answer counts.
    turn: Signal<u32>,
}

/// Loads them, and again when `scope` is another one. Without one there are none.
pub(crate) fn use_overrides(scope: impl FnMut() -> Option<Scope> + 'static) -> Overrides {
    let overrides = Overrides {
        api: use_api(),
        scope: use_memo(scope),
        rows: use_signal(|| None),
        problem: use_signal(|| None),
        turn: use_signal(|| 0),
    };
    use_effect(move || {
        let (mut rows, scope) = (overrides.rows, overrides.scope);
        let _ = scope();
        rows.set(None);
        spawn(overrides.reload());
    });
    overrides
}

impl Overrides {
    pub(crate) fn scope(self) -> Option<Scope> {
        (self.scope)()
    }

    /// What there is, once it is known.
    pub(crate) fn rows(self) -> Option<Vec<Override>> {
        self.rows.cloned()
    }

    /// Why it is not known.
    pub(crate) fn problem(self) -> Option<Failure> {
        self.problem.cloned()
    }

    pub(crate) async fn reload(mut self) {
        let turn = self.turn.peek().wrapping_add(1);
        self.turn.set(turn);
        let (api, scope) = (self.api.peek().clone(), *self.scope.peek());
        let (Some(api), Some(scope)) = (api, scope) else {
            return;
        };
        let answer = api.overrides(scope).await;
        if *self.turn.peek() != turn {
            return;
        }
        match answer {
            Ok(rows) => {
                self.rows.set(Some(rows));
                self.problem.set(None);
            }
            Err(failure) => self.problem.set(Some(failure)),
        }
    }

    /// As the rules of permissions read them.
    pub(crate) fn all(self) -> Option<ScopeOverrides> {
        let rows = self.rows.read();
        let rows = rows.as_ref()?.iter().map(|row| OverrideRow {
            target: row.target.into(),
            rule: OverrideRule {
                allow: row.allow,
                deny: row.deny,
            },
        });
        Some(rows.collect())
    }

    /// Whether only some can see it.
    pub(crate) fn is_private(self, space: SpaceId) -> bool {
        self.all()
            .is_some_and(|all| all.is_hidden_from_everyone(space))
    }

    /// Hides it from everybody who has no other role, or shows it again. Everything else
    /// that is said about them stays.
    pub(crate) async fn set_private(self, space: SpaceId, is_private: bool) -> Answer<()> {
        let (api, scope) = (self.api.peek().clone(), *self.scope.peek());
        let (Some(api), Some(scope)) = (api, scope) else {
            return Ok(());
        };
        let everyone = OverrideTarget::Role(space.everyone_role());
        let before = self
            .rows
            .peek()
            .as_deref()
            .and_then(|rows| saved(rows, everyone));
        let version = override_version(before);
        let after = with_hidden(before.unwrap_or_default(), is_private);
        let answer = if after.is_empty() {
            api.delete_override(scope, everyone, &version).await
        } else {
            put(&api, scope, everyone, after, version).await
        };
        self.reload().await;
        answer
    }
}

const fn with_hidden(rule: OverrideRule, is_private: bool) -> OverrideRule {
    let deny = rule.deny.difference(Permissions::VIEW_CHANNEL);
    OverrideRule {
        allow: rule.allow.difference(Permissions::VIEW_CHANNEL),
        deny: if is_private {
            deny.union(Permissions::VIEW_CHANNEL)
        } else {
            deny
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_a_channel_changes_nothing_else_about_everyone() {
        let before = OverrideRule {
            allow: Permissions::SPEAK | Permissions::VIEW_CHANNEL,
            deny: Permissions::STREAM,
        };
        let hidden = with_hidden(before, true);
        assert_eq!(hidden.allow, Permissions::SPEAK);
        assert_eq!(hidden.deny, Permissions::STREAM | Permissions::VIEW_CHANNEL);
        let shown = with_hidden(hidden, false);
        assert_eq!(shown.allow, Permissions::SPEAK);
        assert_eq!(shown.deny, Permissions::STREAM);
    }
}
