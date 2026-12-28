//! Keeping somebody out of a space.

use std::collections::{HashMap, hash_map::Entry};

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, ServerEvent, User};
use veyvox_store::rusqlite::{Connection, params};

use super::names::shortened;
use crate::{App, Failure, Result, accounts::ProfileRow, clock, hub::Audience, presence::Presence};

const REASON_MAX: usize = 500;

/// `POST /spaces/:id/bans`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct BanMember {
    pub user_id: Option<String>,
    pub reason: Option<String>,
}

/// Somebody who may not come in.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Ban {
    pub space_id: SpaceId,
    pub user_id: UserId,
    pub reason: Option<String>,
    pub banned_by: Option<UserId>,
    pub created_at: i64,
    pub user: Option<User>,
    pub moderator: Option<User>,
}

impl App {
    /// Who is banned from a space, longest first.
    ///
    /// # Errors
    ///
    /// Refuses without `BAN_MEMBERS`.
    pub async fn list_bans(&self, user_id: UserId, space_id: SpaceId) -> Result<Vec<Ban>> {
        self.space_with(user_id, space_id, Permissions::BAN_MEMBERS)?;

        let app = self.clone();
        self.store
            .read(move |connection| load_bans(connection, &app.presence, space_id))
            .await
    }

    /// Bans somebody from a space and takes them out of it, with their roles. They need
    /// not be in it. A request of theirs to join is over.
    ///
    /// # Errors
    ///
    /// Refuses without `BAN_MEMBERS`, the owner, whoever asks, somebody who does not
    /// rank below, and somebody who is banned already.
    pub async fn ban(&self, user_id: UserId, space_id: SpaceId, request: BanMember) -> Result<()> {
        let target = request.user_id.filter(|id| !id.is_empty());
        let target: UserId = target
            .ok_or(ErrorCode::UserIdRequired)?
            .parse()
            .map_err(|_| ErrorCode::UserNotFound)?;
        let reason = request
            .reason
            .and_then(|reason| shortened(&reason, REASON_MAX));

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_in(write, user_id, space_id, Permissions::BAN_MEMBERS)?;
                if target == space.owner_id {
                    return Err(ErrorCode::CannotTargetOwner.into());
                }
                if target == user_id {
                    return Err(ErrorCode::CannotTargetSelf.into());
                }
                if app
                    .facts
                    .account(target)
                    .is_none_or(|account| account.is_deleted)
                {
                    return Err(ErrorCode::UserNotFound.into());
                }
                let own = app.standing_of(write, &space, user_id)?;
                if !own.can_act_on(app.standing_of(write, &space, target)?) {
                    return Err(ErrorCode::RoleHierarchy.into());
                }

                let now = clock::now();
                let banned = write.execute(
                    "INSERT INTO bans (space_id, user_id, reason, banned_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
                     ON CONFLICT DO NOTHING",
                    params![space_id, target, reason, user_id, now],
                )?;
                if banned == 0 {
                    return Err(ErrorCode::AlreadyBanned.into());
                }
                write.execute(
                    "UPDATE join_requests SET status = 'declined', decided_by = ?3, decided_at = ?4 \
                     WHERE space_id = ?1 AND user_id = ?2 AND status = 'pending'",
                    params![space_id, target, user_id, now],
                )?;
                write.execute(
                    "DELETE FROM member_roles WHERE space_id = ?1 AND user_id = ?2",
                    (space_id, target),
                )?;
                if space.members.contains_key(&target) {
                    app.remove_member(write, space_id, target)?;
                }

                let event = ServerEvent::MemberBanned { space_id, reason };
                app.announce(write, Audience::User(target), event);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Lets somebody come in again.
    ///
    /// # Errors
    ///
    /// Refuses without `BAN_MEMBERS`, and with `ban_not_found`.
    pub async fn unban(&self, user_id: UserId, space_id: SpaceId, target: UserId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                app.space_with(user_id, space_id, Permissions::BAN_MEMBERS)?;
                let lifted = write.execute(
                    "DELETE FROM bans WHERE space_id = ?1 AND user_id = ?2",
                    (space_id, target),
                )?;
                if lifted == 0 {
                    return Err(ErrorCode::BanNotFound.into());
                }
                Ok::<_, Failure>(())
            })
            .await
    }
}

/// Whether somebody may not come into a space.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn is_banned(connection: &Connection, space_id: SpaceId, user_id: UserId) -> Result<bool> {
    let is_banned = connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM bans WHERE space_id = ?1 AND user_id = ?2)")?
        .query_row((space_id, user_id), |row| row.get(0))?;
    Ok(is_banned)
}

fn load_bans(connection: &Connection, presence: &Presence, space_id: SpaceId) -> Result<Vec<Ban>> {
    let mut bans = connection
        .prepare_cached(
            "SELECT user_id, reason, banned_by, created_at FROM bans WHERE space_id = ?1 ORDER BY created_at, user_id",
        )?
        .query_map([space_id], |row| {
            Ok(Ban {
                space_id,
                user_id: row.get(0)?,
                reason: row.get(1)?,
                banned_by: row.get(2)?,
                created_at: row.get(3)?,
                user: None,
                moderator: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // A few moderators banned them all.
    let mut moderators: HashMap<UserId, Option<User>> = HashMap::new();
    let load = |id| -> Result<Option<User>> {
        Ok(ProfileRow::load(connection, id)?.map(|profile| profile.view(presence)))
    };
    for ban in &mut bans {
        ban.user = load(ban.user_id)?;
        if let Some(id) = ban.banned_by {
            ban.moderator = match moderators.entry(id) {
                Entry::Occupied(known) => known.get().clone(),
                Entry::Vacant(new) => new.insert(load(id)?).clone(),
            };
        }
    }
    Ok(bans)
}
