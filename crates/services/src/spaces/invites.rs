//! The invite code of a space: getting it, looking at what it leads to, and joining
//! with it.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, Space, Visibility};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{
    bans::is_banned,
    create::new_invite_code,
    join_requests::has_pending,
    view::{SPACE_COLUMNS, load_space, read_space},
};
use crate::{App, Failure, Refusal, Result};

/// `POST /spaces/join` and `POST /spaces/:id/join`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct JoinSpace {
    pub invite_code: Option<String>,
}

/// What somebody with an invite sees of a space before they are in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InvitePreview {
    pub space_id: SpaceId,
    pub space_name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
    pub member_count: i64,
    pub instance_name: String,
    /// How it leads in, as it is now.
    pub visibility: Visibility,
}

impl App {
    /// The invite code of a space, which is made the first time somebody wants it.
    ///
    /// # Errors
    ///
    /// Refuses with `not_space_member` or, in the space, without `CREATE_INVITE`.
    pub async fn invite_code(&self, user_id: UserId, space_id: SpaceId) -> Result<String> {
        if let Err(refusal) = self.space_with(user_id, space_id, Permissions::CREATE_INVITE) {
            // Somebody outside is told to join first, not which permission they lack.
            self.space_for(user_id, space_id)?;
            return Err(refusal);
        }

        self.store
            .write(move |write| {
                write.execute(
                    "UPDATE spaces SET invite_code = ?2 WHERE id = ?1 AND invite_code IS NULL",
                    (space_id, new_invite_code()),
                )?;
                load_space(write, space_id)?
                    .and_then(|space| space.invite_code)
                    .ok_or_else(|| Failure::from(ErrorCode::SpaceNotFound))
            })
            .await
    }

    /// What an invite leads to. Anybody can ask, also without an account.
    ///
    /// # Errors
    ///
    /// Refuses with `invite_not_found`.
    pub async fn preview_invite(&self, code: String) -> Result<InvitePreview> {
        self.store
            .read(move |connection| {
                load_preview(connection, &code)?.ok_or_else(|| ErrorCode::InviteNotFound.into())
            })
            .await
    }

    /// Joins the space of an invite code, which has to be `space_id` if that is given.
    ///
    /// # Errors
    ///
    /// Refuses a code that leads nowhere, somebody who is banned or in it already, and
    /// everybody if the space is joined by request.
    pub async fn join_space(
        &self,
        user_id: UserId,
        space_id: Option<SpaceId>,
        request: JoinSpace,
    ) -> Result<Space> {
        let code = request
            .invite_code
            .filter(|code| !code.is_empty())
            .ok_or(ErrorCode::InviteCodeRequired)?;
        if let Some(space_id) = space_id {
            self.facts.space(space_id).ok_or(ErrorCode::SpaceNotFound)?;
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = space_of(write, &code)?
                    .filter(|space| space_id.is_none_or(|id| id == space.id))
                    .ok_or(ErrorCode::InviteNotFound)?;
                check_entry(write, &space, user_id)?;
                app.add_member(write, space.id, user_id)?;
                Ok::<_, Failure>(space)
            })
            .await
    }
}

/// Whether a code lets somebody in. It follows the space: one that is joined by
/// request lets nobody in by code.
fn check_entry(connection: &Connection, space: &Space, user_id: UserId) -> Result<()> {
    if is_banned(connection, space.id, user_id)? {
        return Err(ErrorCode::UserBanned.into());
    }
    if is_member(connection, space.id, user_id)? {
        return Err(ErrorCode::AlreadyMember.into());
    }
    if space.visibility != Visibility::Request {
        return Ok(());
    }

    if has_pending(connection, space.id, user_id)? {
        return Err(ErrorCode::JoinRequestPending.into());
    }
    Err(Refusal::new(ErrorCode::JoinRequestRequired)
        .with("spaceId", space.id.to_string())
        .into())
}

/// Whether somebody is in a space, as the database has it now.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn is_member(connection: &Connection, space_id: SpaceId, user_id: UserId) -> Result<bool> {
    let is_member = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM space_members WHERE space_id = ?1 AND user_id = ?2)",
        )?
        .query_row((space_id, user_id), |row| row.get(0))?;
    Ok(is_member)
}

/// What the invite code leads to, if it leads anywhere.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn load_preview(connection: &Connection, code: &str) -> Result<Option<InvitePreview>> {
    let Some(space) = space_of(connection, code)? else {
        return Ok(None);
    };
    let (member_count, instance_name) = connection
        .prepare_cached(
            "SELECT (SELECT count(*) FROM space_members WHERE space_id = ?1), instance_name FROM instance_settings",
        )?
        .query_row([space.id], |row| Ok((row.get(0)?, row.get(1)?)))?;

    Ok(Some(InvitePreview {
        space_id: space.id,
        space_name: space.name,
        description: space.description,
        icon: space.icon,
        avatar_color: space.avatar_color,
        member_count,
        instance_name,
        visibility: space.visibility,
    }))
}

fn space_of(connection: &Connection, code: &str) -> Result<Option<Space>> {
    let space = connection
        .prepare_cached(&format!(
            "SELECT {SPACE_COLUMNS} FROM spaces WHERE invite_code = ?1"
        ))?
        .query_row([code], read_space)
        .optional()?;
    Ok(space)
}
