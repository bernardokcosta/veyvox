use serde::Serialize;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{AuthResponse, ErrorBody, ErrorCode, RegisterRequest};
use veyvox_store::{
    StoreError,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{
    AVATAR_COLORS, PASSWORD_MIN,
    invites::{Invite, InviteStatus},
    names,
};
use crate::{App, Refusal, Result, clock};

/// Whether a name can be signed up with.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NameAnswer {
    /// Whether it can.
    pub available: bool,
    /// Why not, in English.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Why not.
    #[serde(flatten)]
    pub error: Option<ErrorBody>,
}

/// Whether an invite works. A wrong one and one that was taken back look the same,
/// so that nobody can find out which there were.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InviteAnswer {
    /// Whether it does.
    pub valid: bool,
    /// Its name, if it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Why not, if it does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

impl App {
    /// Creates an account and signs it in. The first one of an instance manages it.
    ///
    /// # Errors
    ///
    /// Refuses a name or password that is missing, malformed or taken, and while
    /// registration is closed anybody without an invite that works.
    pub async fn sign_up(&self, request: RegisterRequest) -> Result<AuthResponse> {
        if request.username.is_empty() {
            return Err(ErrorCode::UsernameRequired.into());
        }
        if request.password.is_empty() {
            return Err(ErrorCode::PasswordRequired.into());
        }
        let username = names::check(&request.username).map_err(Refusal::from)?;
        if request.password.encode_utf16().count() < PASSWORD_MIN {
            return Err(Refusal::new(ErrorCode::PasswordTooShort)
                .with("min", PASSWORD_MIN)
                .into());
        }

        // Checked before the slow part, and again with the change itself.
        let default_open = self.settings.registration_open;
        let invite = request.invite_token;
        self.store
            .read({
                let invite = invite.clone();
                move |connection| {
                    check_admission(connection, default_open, invite.as_deref()).map(drop)
                }
            })
            .await?;

        let password_hash = self.passwords.hash(request.password).await?;
        let user_id = self.ids.next(UserId::new);
        let redemption_id = self.ids.next(ItemId::new);
        let display_name = request
            .display_name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        let color = avatar_color(request.avatar_color.as_deref());
        let facts = self.facts.clone();

        self.store
            .write(move |write| {
                let invite = check_admission(write, default_open, invite.as_deref())?;
                if is_taken(write, &username)? {
                    return Err(ErrorCode::UsernameTaken.into());
                }

                let now = clock::now();
                write.execute(
                    "INSERT INTO users (id, username, display_name, password_hash, avatar_color, is_admin, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, NOT EXISTS (SELECT 1 FROM users), ?6)",
                    params![user_id, username, display_name, password_hash, color, now],
                )?;
                if let Some(invite) = invite {
                    write.execute("UPDATE invite_links SET used_count = used_count + 1 WHERE id = ?1", [invite.id])?;
                    write.execute(
                        "INSERT INTO invite_redemptions (id, invite_id, user_id, registrant_username, redeemed_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![redemption_id, invite.id, user_id, username, now],
                    )?;
                }
                facts.refresh_account(write, user_id)
            })
            .await?;

        self.issue_session(user_id).await
    }

    /// Whether a name can be signed up with.
    ///
    /// # Errors
    ///
    /// Refuses with `username_required` or `registration_closed`.
    pub async fn check_name(&self, name: &str) -> Result<NameAnswer> {
        if name.is_empty() {
            return Err(ErrorCode::UsernameRequired.into());
        }
        let name = match names::check(name) {
            Ok(name) => name,
            Err(problem) => {
                let error = ErrorBody::from(Refusal::from(problem));
                return Ok(NameAnswer {
                    available: false,
                    reason: Some(error.error.clone()),
                    error: Some(error),
                });
            }
        };

        let default_open = self.settings.registration_open;
        let available = self
            .store
            .read(move |connection| {
                if !is_open(connection, default_open)? {
                    return Err(ErrorCode::RegistrationClosed.into());
                }
                Ok::<_, crate::Failure>(!is_taken(connection, &name)?)
            })
            .await?;
        Ok(NameAnswer {
            available,
            reason: None,
            error: None,
        })
    }

    /// Whether an invite works.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn check_invite(&self, token: String) -> Result<InviteAnswer> {
        let invite = self
            .store
            .read(move |connection| Invite::find(connection, &token))
            .await?;
        let reason = match invite.as_ref().map(Invite::status) {
            Some(InviteStatus::Active) => None,
            Some(InviteStatus::Expired) => Some("expired"),
            Some(InviteStatus::Exhausted) => Some("exhausted"),
            Some(InviteStatus::Revoked) | None => Some("invalid"),
        };

        Ok(InviteAnswer {
            valid: reason.is_none(),
            name: invite
                .filter(|_| reason.is_none())
                .map(|invite| invite.name),
            reason,
        })
    }
}

/// The invite that lets somebody in, or `None` while everybody may come.
fn check_admission(
    connection: &Connection,
    default_open: bool,
    token: Option<&str>,
) -> Result<Option<Invite>> {
    if is_open(connection, default_open)? {
        return Ok(None);
    }

    let token = token
        .filter(|token| !token.is_empty())
        .ok_or(ErrorCode::InviteRequired)?;
    let invite = Invite::find(connection, token)?
        .filter(|invite| invite.status() == InviteStatus::Active)
        .ok_or(ErrorCode::InviteInvalid)?;
    Ok(Some(invite))
}

fn is_open(connection: &Connection, default: bool) -> Result<bool, StoreError> {
    let decided: Option<bool> = connection.query_row(
        "SELECT registration_open FROM instance_settings",
        [],
        |row| row.get(0),
    )?;
    Ok(decided.unwrap_or(default))
}

fn is_taken(connection: &Connection, username: &str) -> Result<bool, StoreError> {
    let found = connection
        .prepare_cached("SELECT 1 FROM users WHERE username = ?1")?
        .query_row([username], |_| Ok(()))
        .optional()?;
    Ok(found.is_some())
}

/// The wanted colour, if there is such a one, or any.
fn avatar_color(wanted: Option<&str>) -> &'static str {
    AVATAR_COLORS
        .iter()
        .find(|color| Some(**color) == wanted)
        .or_else(|| AVATAR_COLORS.get(rand::random_range(0..AVATAR_COLORS.len())))
        .copied()
        .unwrap_or_default()
}
