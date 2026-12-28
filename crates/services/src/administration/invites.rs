//! The links admins make so that somebody can sign up while registration is closed.
//! Using one is in [`crate::accounts`].

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{ErrorCode, Patch};
use veyvox_store::{
    StoreError,
    rusqlite::{self, Connection, OptionalExtension as _, Row, params},
};

use crate::{
    App, Failure, Refusal, Result,
    accounts::invites::{Invite, InviteStatus},
    clock,
};

const NAME_MAX: usize = 64;
const DELETED_NAME: &str = "Deleted User";
const TOKEN_BYTES: usize = 16;

/// Everything [`Summary::read`] reads.
const SUMMARIES: &str = "SELECT {invite}, users.username, users.is_deleted, \
    (SELECT max(redeemed_at) FROM invite_redemptions WHERE invite_id = invite_links.id) \
    FROM invite_links LEFT JOIN users ON users.id = invite_links.created_by";

/// An invite as admins see it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InviteSummary {
    pub id: ItemId,
    pub token: String,
    pub name: String,
    pub status: InviteStatus,
    /// `None` for as many as there are.
    pub max_uses: Option<i64>,
    pub used_count: i64,
    /// `None` for never.
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub created_by: UserId,
    pub created_by_username: Option<String>,
    pub created_at: i64,
    pub last_redeemed_at: Option<i64>,
    /// What to send somebody.
    pub url: String,
}

/// `POST /admin/invites`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewInvite {
    pub name: String,
    pub max_uses: Option<i64>,
    pub expires_at: Option<i64>,
}

/// `PATCH /admin/invites/{id}`, and what goes with taking one back into use.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeInvite {
    pub name: Option<String>,
    pub max_uses: Patch<i64>,
    pub expires_at: Patch<i64>,
}

/// An invite that can be used again.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reinstated {
    /// The invite.
    pub invite: InviteSummary,
    /// Whether it has another link now, because the old one was revoked.
    pub token_rotated: bool,
}

/// Somebody who signed up with an invite.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Redemption {
    pub id: ItemId,
    pub user_id: Option<UserId>,
    /// The name they signed up with.
    pub registrant_username: String,
    pub current_username: Option<String>,
    pub is_deleted: bool,
    pub redeemed_at: i64,
}

impl App {
    /// Makes an invite.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, or with what is wrong with a value.
    pub async fn create_invite(&self, user_id: UserId, new: NewInvite) -> Result<InviteSummary> {
        self.require_admin(user_id)?;
        let name = checked_name(&new.name)?;
        check_uses(new.max_uses, 0)?;
        if new.expires_at.is_some_and(|expiry| expiry <= clock::now()) {
            return Err(ErrorCode::InviteExpiryPast.into());
        }

        let (app, id) = (self.clone(), self.ids.next(ItemId::new));
        self.store
            .write(move |write| {
                write.execute(
                    "INSERT INTO invite_links (id, token, name, created_by, created_at, max_uses, expires_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, new_token(), name, user_id, clock::now(), new.max_uses, new.expires_at],
                )?;
                app.summary(write, id)
            })
            .await
    }

    /// The invites that can be used, or all the others, the newest first.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn list_invites(
        &self,
        user_id: UserId,
        archived: bool,
    ) -> Result<Vec<InviteSummary>> {
        self.require_admin(user_id)?;

        let app = self.clone();
        let mut invites: Vec<InviteSummary> = self
            .store
            .read(move |connection| {
                let sql = format!("{} ORDER BY invite_links.id DESC", summaries());
                let invites = connection
                    .prepare_cached(&sql)?
                    .query_map([], |row| app.read_summary(row))?
                    .collect::<Result<_, _>>()?;
                Ok::<_, StoreError>(invites)
            })
            .await?;
        invites.retain(|invite| (invite.status != InviteStatus::Active) == archived);
        Ok(invites)
    }

    /// Changes an invite that was not revoked.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `invite_not_found`, `invite_revoked`, or with what is
    /// wrong with a value.
    pub async fn change_invite(
        &self,
        user_id: UserId,
        id: ItemId,
        change: ChangeInvite,
    ) -> Result<InviteSummary> {
        self.require_admin(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let invite = load(write, id)?;
                if invite.revoked_at.is_some() {
                    return Err(ErrorCode::InviteRevoked.into());
                }
                save(write, &changed(invite, change)?)?;
                app.summary(write, id)
            })
            .await
    }

    /// Makes an invite useless.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `invite_not_found` or `invite_revoked`.
    pub async fn revoke_invite(&self, user_id: UserId, id: ItemId) -> Result<InviteSummary> {
        self.require_admin(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let invite = load(write, id)?;
                if invite.revoked_at.is_some() {
                    return Err(ErrorCode::InviteRevoked.into());
                }
                save(
                    write,
                    &Invite {
                        revoked_at: Some(clock::now()),
                        ..invite
                    },
                )?;
                app.summary(write, id)
            })
            .await
    }

    /// Takes an invite back into use. A revoked one gets another link, so that the one
    /// that was not to be used stays useless.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `invite_not_found`, `invite_active`, and with
    /// `invite_still_unusable` if the change leaves it used up or too old.
    pub async fn reinstate_invite(
        &self,
        user_id: UserId,
        id: ItemId,
        change: ChangeInvite,
    ) -> Result<Reinstated> {
        self.require_admin(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let mut invite = load(write, id)?;
                let status = invite.status();
                if status == InviteStatus::Active {
                    return Err(ErrorCode::InviteActive.into());
                }

                let token_rotated = status == InviteStatus::Revoked;
                if token_rotated {
                    invite.revoked_at = None;
                    invite.token = new_token();
                }
                let name = None;
                let invite = changed(invite, ChangeInvite { name, ..change })?;
                if invite.status() != InviteStatus::Active {
                    return Err(ErrorCode::InviteStillUnusable.into());
                }

                save(write, &invite)?;
                Ok::<_, Failure>(Reinstated {
                    invite: app.summary(write, id)?,
                    token_rotated,
                })
            })
            .await
    }

    /// Deletes an invite and who used it. Their accounts stay.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden` or `invite_not_found`.
    pub async fn delete_invite(&self, user_id: UserId, id: ItemId) -> Result<()> {
        self.require_admin(user_id)?;
        self.store
            .write(move |write| {
                let deleted = write.execute("DELETE FROM invite_links WHERE id = ?1", [id])?;
                if deleted == 0 {
                    return Err(ErrorCode::InviteNotFound.into());
                }
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Who signed up with an invite, the last first.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn list_redemptions(&self, user_id: UserId, id: ItemId) -> Result<Vec<Redemption>> {
        self.require_admin(user_id)?;
        let redemptions = self
            .store
            .read(move |connection| {
                let redemptions = connection
                    .prepare_cached(
                        "SELECT invite_redemptions.id, user_id, registrant_username, users.username, \
                                coalesce(users.is_deleted, 0), redeemed_at \
                         FROM invite_redemptions LEFT JOIN users ON users.id = user_id \
                         WHERE invite_id = ?1 ORDER BY redeemed_at DESC, invite_redemptions.id DESC",
                    )?
                    .query_map([id], read_redemption)?
                    .collect::<Result<_, _>>()?;
                Ok::<_, StoreError>(redemptions)
            })
            .await?;
        Ok(redemptions)
    }

    fn summary(&self, connection: &Connection, id: ItemId) -> Result<InviteSummary> {
        let sql = format!("{} WHERE invite_links.id = ?1", summaries());
        let summary = connection
            .prepare_cached(&sql)?
            .query_row([id], |row| self.read_summary(row))?;
        Ok(summary)
    }

    fn read_summary(&self, row: &Row<'_>) -> rusqlite::Result<InviteSummary> {
        let invite = Invite::read(row)?;
        Ok(InviteSummary {
            status: invite.status(),
            url: format!(
                "{}/register?invite={}",
                self.settings.public_origin, invite.token
            ),
            id: invite.id,
            token: invite.token,
            name: invite.name,
            max_uses: invite.max_uses,
            used_count: invite.used_count,
            expires_at: invite.expires_at,
            revoked_at: invite.revoked_at,
            created_by: invite.created_by,
            created_by_username: shown_name(row.get(9)?, row.get::<_, Option<_>>(10)?),
            created_at: invite.created_at,
            last_redeemed_at: row.get(11)?,
        })
    }
}

fn summaries() -> String {
    SUMMARIES.replace("{invite}", Invite::COLUMNS)
}

fn read_redemption(row: &Row<'_>) -> rusqlite::Result<Redemption> {
    let is_deleted = row.get(4)?;
    Ok(Redemption {
        id: row.get(0)?,
        user_id: row.get(1)?,
        registrant_username: row.get(2)?,
        current_username: shown_name(row.get(3)?, Some(is_deleted)),
        is_deleted,
        redeemed_at: row.get(5)?,
    })
}

fn shown_name(name: Option<String>, is_deleted: Option<bool>) -> Option<String> {
    if is_deleted == Some(true) {
        Some(DELETED_NAME.to_owned())
    } else {
        name
    }
}

fn load(connection: &Connection, id: ItemId) -> Result<Invite> {
    connection
        .prepare_cached(&format!(
            "SELECT {} FROM invite_links WHERE id = ?1",
            Invite::COLUMNS
        ))?
        .query_row([id], Invite::read)
        .optional()?
        .ok_or_else(|| ErrorCode::InviteNotFound.into())
}

fn save(connection: &Connection, invite: &Invite) -> Result<()> {
    connection.execute(
        "UPDATE invite_links SET token = ?2, name = ?3, max_uses = ?4, expires_at = ?5, revoked_at = ?6 \
         WHERE id = ?1",
        params![
            invite.id,
            invite.token,
            invite.name,
            invite.max_uses,
            invite.expires_at,
            invite.revoked_at
        ],
    )?;
    Ok(())
}

/// The invite after a change. It may end in the past: that is one way to end it.
fn changed(mut invite: Invite, change: ChangeInvite) -> Result<Invite, Refusal> {
    if let Some(name) = change.name {
        invite.name = checked_name(&name)?;
    }
    if let Some(max_uses) = change.max_uses.change() {
        check_uses(max_uses, invite.used_count)?;
        invite.max_uses = max_uses;
    }
    invite.expires_at = change.expires_at.apply(invite.expires_at);
    Ok(invite)
}

fn checked_name(name: &str) -> Result<String, Refusal> {
    let name = name.trim();
    if (1..=NAME_MAX).contains(&name.encode_utf16().count()) {
        Ok(name.to_owned())
    } else {
        Err(Refusal::new(ErrorCode::InviteNameLength)
            .with("min", 1)
            .with("max", NAME_MAX))
    }
}

/// Nobody can allow fewer uses than there were, or none.
fn check_uses(max_uses: Option<i64>, used: i64) -> Result<(), Refusal> {
    let min = used.max(1);
    if max_uses.is_some_and(|max| max < min) {
        return Err(Refusal::new(ErrorCode::InviteUsesTooFew).with("min", min));
    }
    Ok(())
}

fn new_token() -> String {
    BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; TOKEN_BYTES]>())
}
