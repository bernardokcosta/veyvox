//! The password of an account.

use serde::Deserialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::StoreError;

use super::PASSWORD_MIN;
use crate::{App, Failure, Refusal, Result, clock};

/// `POST /users/@me/change-password`.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangePassword {
    pub current_password: String,
    pub new_password: String,
}

impl App {
    /// Whether this is somebody's password.
    ///
    /// # Errors
    ///
    /// Refuses with `password_required`, or with `rate_limited` after many tries.
    pub async fn is_password(&self, user_id: UserId, password: String) -> Result<bool> {
        if password.is_empty() {
            return Err(ErrorCode::PasswordRequired.into());
        }
        self.password_checks.take(user_id)?;

        let (hash, _) = self.password_of(user_id).await?;
        self.passwords.verify(password, hash).await
    }

    /// Changes somebody's password, signs them out everywhere, and returns a new
    /// session for whoever changed it.
    ///
    /// # Errors
    ///
    /// Refuses with `password_too_short`, `password_required`, `rate_limited` or
    /// `current_password_incorrect`.
    pub async fn change_password(&self, user_id: UserId, change: ChangePassword) -> Result<String> {
        if change.new_password.encode_utf16().count() < PASSWORD_MIN {
            return Err(Refusal::new(ErrorCode::PasswordTooShort)
                .with("min", PASSWORD_MIN)
                .into());
        }
        if !self.is_password(user_id, change.current_password).await? {
            return Err(ErrorCode::CurrentPasswordIncorrect.into());
        }

        self.replace_password(user_id, change.new_password).await?;
        Ok(self.issue_session(user_id).await?.token)
    }

    /// Gives an account another password and ends whatever the old one started:
    /// sessions, connections and notifications.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub(crate) async fn replace_password(&self, user_id: UserId, password: String) -> Result<()> {
        let hash = self.passwords.hash(password).await?;

        let app = self.clone();
        self.store
            .write(move |write| {
                // Later than the last change, whatever the clock says, or a session
                // from before could still be good.
                write.execute(
                    "UPDATE users SET password_hash = ?2, \
                     password_changed_at = max(?3, coalesce(password_changed_at, 0) + 1) \
                     WHERE id = ?1 AND is_deleted = 0",
                    (user_id, hash, clock::now()),
                )?;
                write.execute(
                    "DELETE FROM push_subscriptions WHERE user_id = ?1",
                    [user_id],
                )?;
                app.facts.refresh_account(write, user_id)?;
                write.after_commit(move || app.sign_out(user_id));
                Ok::<_, Failure>(())
            })
            .await
    }

    async fn password_of(&self, user_id: UserId) -> Result<(String, String)> {
        let found = self
            .store
            .read(move |connection| {
                Ok::<_, StoreError>(connection.query_row(
                    "SELECT password_hash, username FROM users WHERE id = ?1",
                    [user_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .await?;
        Ok(found)
    }
}
