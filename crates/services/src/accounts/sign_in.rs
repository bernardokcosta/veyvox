use veyvox_domain::{accounts::normalize_name, ids::UserId};
use veyvox_protocol::{AuthResponse, ErrorCode, LoginRequest};
use veyvox_store::{StoreError, rusqlite::OptionalExtension};

use super::ProfileRow;
use crate::{App, Result, clock};

/// How much of a name a limit remembers. Longer ones cannot exist, but older names
/// can be longer than new ones.
const LIMITED_NAME: usize = 256;

struct Credentials {
    user_id: UserId,
    password_hash: String,
    password_changed_at: Option<i64>,
    is_deleted: bool,
}

impl App {
    /// Signs somebody in with their password. `address` is where they ask from:
    /// guessing one name from one place is slowed down.
    ///
    /// # Errors
    ///
    /// Refuses with `username_required`, `password_required`, `rate_limited`,
    /// `invalid_credentials` or `account_deleted`.
    pub async fn sign_in(&self, request: LoginRequest, address: &str) -> Result<AuthResponse> {
        if request.username.is_empty() {
            return Err(ErrorCode::UsernameRequired.into());
        }
        if request.password.is_empty() {
            return Err(ErrorCode::PasswordRequired.into());
        }

        let username = normalize_name(&request.username);
        let attempt = (
            address.to_owned(),
            username.chars().take(LIMITED_NAME).collect(),
        );
        self.sign_ins.take(attempt.clone())?;

        let Some(found) = self.credentials(username).await? else {
            self.passwords
                .verify(request.password, String::new())
                .await?;
            return Err(ErrorCode::InvalidCredentials.into());
        };
        if found.is_deleted {
            return Err(ErrorCode::AccountDeleted.into());
        }
        if !self
            .passwords
            .verify(request.password, found.password_hash)
            .await?
        {
            return Err(ErrorCode::InvalidCredentials.into());
        }

        // Checking takes a while. The password may have changed, or the account gone.
        let account = self
            .facts
            .account(found.user_id)
            .filter(|account| !account.is_deleted)
            .ok_or(ErrorCode::AccountDeleted)?;
        if account.password_changed_at != found.password_changed_at {
            return Err(ErrorCode::InvalidCredentials.into());
        }

        self.sign_ins.refund(&attempt);
        self.issue_session(found.user_id).await
    }

    /// A new session for an account, and the account.
    pub(crate) async fn issue_session(&self, user_id: UserId) -> Result<AuthResponse> {
        let profile = self
            .store
            .read(move |connection| ProfileRow::load(connection, user_id))
            .await?
            .ok_or(ErrorCode::AccountDeleted)?;
        let account = self
            .facts
            .account(user_id)
            .ok_or(ErrorCode::AccountDeleted)?;
        // Never before the last change of the password, whatever the clock says.
        let issued_at = clock::now().max(account.password_changed_at.unwrap_or_default());

        Ok(AuthResponse {
            token: self.sessions.sign(user_id, &account.username, issued_at)?,
            user: profile.own_view(&self.presence),
        })
    }

    async fn credentials(&self, username: String) -> Result<Option<Credentials>> {
        let found = self
            .store
            .read(move |connection| {
                Ok::<_, StoreError>(
                    connection
                        .prepare_cached(
                            "SELECT id, password_hash, password_changed_at, is_deleted FROM users WHERE username = ?1",
                        )?
                        .query_row([username], |row| {
                            Ok(Credentials {
                                user_id: row.get(0)?,
                                password_hash: row.get(1)?,
                                password_changed_at: row.get(2)?,
                                is_deleted: row.get(3)?,
                            })
                        })
                        .optional()?,
                )
            })
            .await?;
        Ok(found)
    }
}
