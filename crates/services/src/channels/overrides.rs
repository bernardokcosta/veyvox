//! What a channel or a category changes about the permissions of a role or a member.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{CategoryId, ConversationId, RoleId, UserId},
    permissions::{
        HeldBitsRefusal, OverrideRow, OverrideRule, OverrideTarget, Permissions, ScopeOverrides,
        check_override_change, override_set_version, override_version,
    },
};
use veyvox_protocol::{ChannelKind, ErrorCode};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::categories;
use crate::{App, Refusal, Result, facts::Space};

/// What has overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum OverrideScope {
    Channel(ConversationId),
    Category(CategoryId),
}

impl From<ConversationId> for OverrideScope {
    fn from(id: ConversationId) -> Self {
        Self::Channel(id)
    }
}

impl From<CategoryId> for OverrideScope {
    fn from(id: CategoryId) -> Self {
        Self::Category(id)
    }
}

/// An override as somebody who manages roles sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    /// The channel it is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<ConversationId>,
    /// Or the category.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_id: Option<CategoryId>,
    /// Whom it is for.
    #[serde(flatten)]
    pub target: Target,
    /// What it grants.
    pub allow: Permissions,
    /// What it takes away.
    pub deny: Permissions,
    /// To be sent with a change, so that nobody overwrites what they did not see.
    pub version: String,
}

/// Whom an override is for, as JSON has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "targetType", content = "targetId", rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Target {
    Role(RoleId),
    Member(UserId),
}

/// `PUT /channels/{id}/overrides`, and the same of a category.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct SetOverride {
    pub target_type: String,
    pub target_id: String,
    pub allow: Option<String>,
    pub deny: Option<String>,
    /// What the editor loaded. Without it, whatever is there is replaced.
    pub version: Option<String>,
}

/// Whether an override is about to be there or to be gone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Set,
    Delete,
}

impl App {
    /// The overrides of a channel or a category.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `category_not_found`, and anybody who does
    /// not manage roles.
    pub async fn list_overrides(
        &self,
        user_id: UserId,
        scope: OverrideScope,
    ) -> Result<Vec<Override>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                app.managed_space(connection, user_id, scope)?;
                let (channel_id, category_id) = match scope {
                    OverrideScope::Channel(id) => (Some(id), None),
                    OverrideScope::Category(id) => (None, Some(id)),
                };

                let rows = scope.rows(connection)?;
                Ok(rows
                    .into_iter()
                    .map(|OverrideRow { target, rule }| Override {
                        channel_id,
                        category_id,
                        target: target.into(),
                        allow: rule.allow,
                        deny: rule.deny,
                        version: override_version(Some(rule)),
                    })
                    .collect())
            })
            .await
    }

    /// Sets what a role or a member may do in a channel or a category. Returns the
    /// version of it.
    ///
    /// # Errors
    ///
    /// Refuses whoever does not manage roles, a role or member above them, permissions
    /// they lack themselves, and with `overrides_conflict` a change to something that
    /// is no longer what they saw.
    pub async fn set_override(
        &self,
        user_id: UserId,
        scope: OverrideScope,
        request: SetOverride,
    ) -> Result<String> {
        let target = parse_target(&request.target_type, &request.target_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.managed_space(write, user_id, scope)?;
                let rule = OverrideRule {
                    allow: parse_bits(request.allow.as_deref())?,
                    deny: parse_bits(request.deny.as_deref())?,
                };
                check_version(request.version.as_deref())?;
                app.check_target(&space, user_id, target, Change::Set)?;

                let before = scope.rule(write, target)?;
                let speaks_newly = rule.allow.contains(Permissions::SPEAK)
                    && !before.is_some_and(|rule| rule.allow.contains(Permissions::SPEAK));
                if speaks_newly && is_afk_channel(write, &space, scope)? {
                    return Err(ErrorCode::OverrideBitsInvalid.into());
                }
                if is_stale(before, request.version.as_deref()) {
                    return Err(ErrorCode::OverridesConflict.into());
                }
                app.check_held(&space, user_id, before, rule)?;

                scope.store(write, target, rule)?;
                app.overrides_changed(write, &space, scope)?;
                Ok(override_version(Some(rule)))
            })
            .await
    }

    /// Takes an override away. One that is not there is gone already.
    ///
    /// # Errors
    ///
    /// Refuses as [`App::set_override`] does.
    pub async fn delete_override(
        &self,
        user_id: UserId,
        scope: OverrideScope,
        (target_type, target_id): (String, String),
        version: Option<String>,
    ) -> Result<()> {
        check_version(version.as_deref())?;
        let target = parse_target(&target_type, &target_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.managed_space(write, user_id, scope)?;
                app.check_target(&space, user_id, target, Change::Delete)?;
                let Some(before) = scope.rule(write, target)? else {
                    return Ok(());
                };
                if is_stale(Some(before), version.as_deref()) {
                    return Err(ErrorCode::OverridesConflict.into());
                }
                // Or deleting and setting again would undo what they may not change.
                app.check_held(&space, user_id, Some(before), OverrideRule::default())?;

                scope.delete(write, target)?;
                app.overrides_changed(write, &space, scope)
            })
            .await
    }

    /// Drops the overrides of a channel, so that it follows its category again. Returns
    /// the version of having none.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_in_category`, with `overrides_conflict` if they are not
    /// what the editor saw, and if one that says something else than the category may not
    /// be deleted by them.
    pub async fn sync_overrides(
        &self,
        user_id: UserId,
        id: ConversationId,
        version: Option<String>,
    ) -> Result<String> {
        let Some(version) = version.filter(|version| !version.is_empty()) else {
            return Err(ErrorCode::ValidationFailed.into());
        };

        let app = self.clone();
        self.store
            .write(move |write| {
                let scope = OverrideScope::Channel(id);
                let space = app.managed_space(write, user_id, scope)?;
                let category_id = category_of(write, id)?.ok_or(ErrorCode::ChannelNotInCategory)?;

                let rows = scope.rows(write)?;
                if override_set_version(&rows.iter().copied().collect()) != version {
                    return Err(ErrorCode::OverridesConflict.into());
                }
                let category: ScopeOverrides = OverrideScope::Category(category_id)
                    .rows(write)?
                    .into_iter()
                    .collect();
                for OverrideRow { target, rule } in rows {
                    if rule.is_empty() || category.get(target) == Some(rule) {
                        continue;
                    }
                    app.check_target(&space, user_id, target, Change::Delete)?;
                    app.check_held(&space, user_id, Some(rule), OverrideRule::default())?;
                }

                write.execute("DELETE FROM channel_overrides WHERE channel_id = ?1", [id])?;
                app.overrides_changed(write, &space, scope)?;
                Ok(override_set_version(&ScopeOverrides::default()))
            })
            .await
    }

    /// The space of a channel or category, for somebody who manages its roles. They
    /// alone read overrides, and change them.
    fn managed_space(
        &self,
        connection: &Connection,
        user_id: UserId,
        scope: OverrideScope,
    ) -> Result<std::sync::Arc<Space>> {
        let space_id = match scope {
            OverrideScope::Channel(id) => {
                self.facts
                    .space_of(id)
                    .ok_or(ErrorCode::ChannelNotFound)?
                    .id
            }
            OverrideScope::Category(id) => categories::space_of(connection, id)?,
        };
        self.space_with(user_id, space_id, Permissions::MANAGE_ROLES)
    }

    /// Nobody changes what is above them, or as high. Themselves they may.
    fn check_target(
        &self,
        space: &Space,
        user_id: UserId,
        target: OverrideTarget,
        change: Change,
    ) -> Result<()> {
        let own = space.standing(user_id, self.facts.is_admin(user_id));
        let is_below = match target {
            OverrideTarget::Role(id) => match space.roles.get(&id) {
                Some(role) => own.can_manage_role_at(role.position),
                // What is left of a role that is gone can go as well.
                None if change == Change::Delete => true,
                None => {
                    return Err(Refusal::new(ErrorCode::RoleNotInSpace)
                        .with("roleId", id.to_string())
                        .into());
                }
            },
            OverrideTarget::Member(id) => {
                id == user_id || own.can_act_on(space.standing(id, self.facts.is_admin(id)))
            }
        };

        if is_below {
            Ok(())
        } else {
            Err(ErrorCode::RoleHierarchy.into())
        }
    }

    /// Nobody changes a permission they do not have in the space.
    fn check_held(
        &self,
        space: &Space,
        user_id: UserId,
        before: Option<OverrideRule>,
        after: OverrideRule,
    ) -> Result<()> {
        let held = space.permissions(user_id, self.facts.is_admin(user_id));

        check_override_change(held, before.unwrap_or_default(), after).map_err(|refusal| {
            match refusal {
                HeldBitsRefusal::Grant => ErrorCode::CannotGrantUnownedPermissions,
                HeldBitsRefusal::Deny => ErrorCode::CannotDenyUnownedPermissions,
                HeldBitsRefusal::Change => ErrorCode::CannotChangeUnownedPermissions,
            }
            .into()
        })
    }

    fn overrides_changed(
        &self,
        write: &mut Write<'_>,
        space: &Space,
        scope: OverrideScope,
    ) -> Result<()> {
        match scope {
            OverrideScope::Channel(id) => self.refresh_visibility(write, space, &[id]),
            OverrideScope::Category(id) => {
                let channels = categories::channels_of(write, id)?;
                self.refresh_visibility(write, space, &channels)?;
                if let Some(category) = categories::load(write, space, id)? {
                    self.announce_category(write, category);
                }
                Ok(())
            }
        }
    }
}

impl From<OverrideTarget> for Target {
    fn from(target: OverrideTarget) -> Self {
        match target {
            OverrideTarget::Role(id) => Self::Role(id),
            OverrideTarget::Member(id) => Self::Member(id),
        }
    }
}

impl OverrideScope {
    /// The table, its column with the id, and the id.
    const fn stored(self) -> (&'static str, &'static str, i64) {
        match self {
            Self::Channel(id) => ("channel_overrides", "channel_id", id.get().cast_signed()),
            Self::Category(id) => ("category_overrides", "category_id", id.get().cast_signed()),
        }
    }

    fn rows(self, connection: &Connection) -> Result<Vec<OverrideRow>> {
        let (table, column, id) = self.stored();
        let rows = connection
            .prepare_cached(&format!(
                "SELECT target_type, target_id, allow, deny FROM {table} WHERE {column} = ?1 \
                 ORDER BY target_type, target_id"
            ))?
            .query_map([id], |row| {
                let kind: String = row.get(0)?;
                let target_id: i64 = row.get(1)?;
                let rule = OverrideRule {
                    allow: row.get(2)?,
                    deny: row.get(3)?,
                };
                Ok(
                    OverrideTarget::from_stored(&kind, target_id.cast_unsigned())
                        .map(|target| OverrideRow { target, rule }),
                )
            })?
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    fn rule(self, connection: &Connection, target: OverrideTarget) -> Result<Option<OverrideRule>> {
        let (table, column, id) = self.stored();
        let (kind, target_id) = stored_target(target);
        let rule = connection
            .prepare_cached(&format!(
                "SELECT allow, deny FROM {table} WHERE {column} = ?1 AND target_type = ?2 AND target_id = ?3"
            ))?
            .query_row((id, kind, target_id), |row| {
                Ok(OverrideRule {
                    allow: row.get(0)?,
                    deny: row.get(1)?,
                })
            })
            .optional()?;
        Ok(rule)
    }

    fn store(self, write: &Write<'_>, target: OverrideTarget, rule: OverrideRule) -> Result<()> {
        let (table, column, id) = self.stored();
        let (kind, target_id) = stored_target(target);
        write.execute(
            &format!(
                "INSERT INTO {table} ({column}, target_type, target_id, allow, deny) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT DO UPDATE SET allow = excluded.allow, deny = excluded.deny"
            ),
            params![id, kind, target_id, rule.allow, rule.deny],
        )?;
        Ok(())
    }

    fn delete(self, write: &Write<'_>, target: OverrideTarget) -> Result<()> {
        let (table, column, id) = self.stored();
        let (kind, target_id) = stored_target(target);
        write.execute(
            &format!(
                "DELETE FROM {table} WHERE {column} = ?1 AND target_type = ?2 AND target_id = ?3"
            ),
            (id, kind, target_id),
        )?;
        Ok(())
    }
}

const fn stored_target(target: OverrideTarget) -> (&'static str, i64) {
    match target {
        OverrideTarget::Role(id) => ("role", id.get().cast_signed()),
        OverrideTarget::Member(id) => ("member", id.get().cast_signed()),
    }
}

fn parse_target(kind: &str, id: &str) -> Result<OverrideTarget> {
    // An unknown kind is told before a missing id.
    OverrideTarget::from_stored(kind, 0).ok_or(ErrorCode::OverrideTargetInvalid)?;
    let id = id.parse().map_err(|_| ErrorCode::OverrideTargetRequired)?;

    OverrideTarget::from_stored(kind, id).ok_or_else(|| ErrorCode::OverrideTargetInvalid.into())
}

/// Permissions of a request. None sent are none.
fn parse_bits(bits: Option<&str>) -> Result<Permissions> {
    bits.map_or_else(
        || Ok(Permissions::empty()),
        |bits| Permissions::parse_wire(bits).map_err(|_| ErrorCode::OverrideBitsInvalid.into()),
    )
}

fn check_version(version: Option<&str>) -> Result<()> {
    if version == Some("") {
        return Err(ErrorCode::ValidationFailed.into());
    }
    Ok(())
}

/// Whether an editor saw something else than what is there. Without a version nobody
/// knows.
fn is_stale(stored: Option<OverrideRule>, seen: Option<&str>) -> bool {
    seen.is_some_and(|seen| override_version(stored) != seen)
}

/// Whether nobody may speak there, whatever an override says.
fn is_afk_channel(connection: &Connection, space: &Space, scope: OverrideScope) -> Result<bool> {
    let OverrideScope::Channel(id) = scope else {
        return Ok(false);
    };
    let is_voice = space
        .channels
        .get(&id)
        .is_some_and(|channel| channel.kind == ChannelKind::Voice);
    let is_afk: Option<bool> = connection.query_row(
        "SELECT afk_channel_id = ?2 FROM spaces WHERE id = ?1",
        (space.id, id),
        |row| row.get(0),
    )?;
    Ok(is_voice && is_afk.unwrap_or_default())
}

fn category_of(connection: &Connection, id: ConversationId) -> Result<Option<CategoryId>> {
    let category_id = connection
        .query_row(
            "SELECT category_id FROM channels WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    category_id.ok_or_else(|| ErrorCode::ChannelNotFound.into())
}
