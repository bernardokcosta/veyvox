//! The accounts of the instance: finding them, making admins, and helping people who
//! forgot their password.

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{ErrorCode, ServerEvent, Status, User};
use veyvox_store::{
    StoreError, Write,
    rusqlite::{Connection, named_params},
};

use crate::{
    App, Failure, Refusal, Result,
    accounts::{PROFILE_COLUMNS, ProfileRow, deletion},
    hub::Audience,
};

const PAGE_SIZE: u32 = 50;
const MAX_PAGE_SIZE: u32 = 100;
const TEMPORARY_PASSWORD_BYTES: usize = 12;

/// Which accounts a filter leaves. Dates that are none do not filter.
const FILTER: &str = "(:deleted OR users.is_deleted = 0) \
    AND (:pattern IS NULL OR users.username LIKE :pattern ESCAPE '\\' OR users.display_name LIKE :pattern ESCAPE '\\') \
    AND CASE :role WHEN 'admin' THEN users.is_admin = 1 WHEN 'non-admin' THEN users.is_admin = 0 \
        WHEN 'bot' THEN users.is_bot = 1 ELSE 1 END \
    AND users.created_at >= coalesce(unixepoch(:after) * 1000, users.created_at) \
    AND users.created_at < coalesce(unixepoch(:before, '+1 day') * 1000, users.created_at + 1)";

/// Which accounts to list. What nobody can make sense of counts as not said.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountQuery {
    /// Part of a name.
    pub q: Option<String>,
    /// From 1.
    pub page: Option<String>,
    /// Accounts on a page.
    pub page_size: Option<String>,
    /// `true` to see what is left of deleted ones.
    pub show_deleted: Option<String>,
    /// `admin`, `non-admin` or `bot`.
    pub role: Option<String>,
    /// The first day.
    pub joined_after: Option<String>,
    /// The last day, all of it.
    pub joined_before: Option<String>,
    /// `oldest`, `az` or `za`. Otherwise the newest are first.
    pub sort: Option<String>,
}

/// An account as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct AdminUser {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_color: Option<String>,
    pub status: Status,
    pub is_admin: bool,
    pub is_bot: bool,
    pub is_deleted: bool,
    pub created_at: i64,
}

/// `GET /admin/users`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct AccountPage {
    pub users: Vec<AdminUser>,
    /// All that the filter leaves.
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

impl From<User> for AdminUser {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar: user.avatar,
            avatar_color: user.avatar_color,
            status: user.status,
            is_admin: user.is_admin,
            is_bot: user.is_bot,
            is_deleted: user.is_deleted,
            created_at: user.created_at,
        }
    }
}

impl App {
    /// One page of the accounts there are.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn list_accounts(
        &self,
        admin_id: UserId,
        query: AccountQuery,
    ) -> Result<AccountPage> {
        self.require_admin(admin_id)?;

        let page = number(query.page.as_deref(), 1).max(1);
        let page_size = number(query.page_size.as_deref(), PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
        let (rows, total) = self
            .store
            .read(move |connection| find(connection, &query, page, page_size))
            .await?;
        Ok(AccountPage {
            users: rows
                .into_iter()
                .map(|row| row.view(&self.presence).into())
                .collect(),
            total,
            page,
            page_size,
        })
    }

    /// Lets somebody administer the instance, or no longer.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `user_not_found`, `deleted_user_role_change`, or
    /// `last_admin_cannot_be_demoted`.
    pub async fn set_admin(
        &self,
        admin_id: UserId,
        user_id: UserId,
        is_admin: bool,
    ) -> Result<AdminUser> {
        self.require_admin(admin_id)?;

        let app = self.clone();
        let changed = self
            .store
            .write(move |write| app.write_role(write, admin_id, user_id, is_admin))
            .await?;
        Ok(changed.into())
    }

    fn write_role(
        &self,
        write: &mut Write<'_>,
        admin_id: UserId,
        user_id: UserId,
        is_admin: bool,
    ) -> Result<User> {
        // Somebody may have taken it from whoever asks while this waited.
        if !has_role(write, admin_id)? {
            return Err(ErrorCode::Forbidden.into());
        }
        let old = ProfileRow::load(write, user_id)?
            .ok_or(ErrorCode::UserNotFound)?
            .view(&self.presence);
        if old.is_deleted {
            return Err(ErrorCode::DeletedUserRoleChange.into());
        }
        if !is_admin && deletion::is_last_admin(write, user_id)? {
            return Err(ErrorCode::LastAdminCannotBeDemoted.into());
        }

        write.execute(
            "UPDATE users SET is_admin = ?2 WHERE id = ?1",
            (user_id, is_admin),
        )?;
        self.facts.refresh_account(write, user_id)?;

        let user = User {
            is_admin,
            ..old.clone()
        };
        let event = ServerEvent::UserUpdated { user: user.clone() };
        self.announce(write, Audience::User(user_id), event);
        if old.is_admin != is_admin {
            self.announce_own_access(write, user_id);
        }
        Ok(user)
    }

    /// An admin may do everything everywhere, so what somebody may do changed in each
    /// of their spaces, and for nobody else.
    fn announce_own_access(&self, write: &mut Write<'_>, user_id: UserId) {
        for space in self.facts.spaces_of(user_id) {
            let space_id = space.id;
            let event = ServerEvent::SpaceAccessChanged { space_id };
            self.announce(write, Audience::User(user_id), event);

            let app = self.clone();
            write.after_commit(move || app.voice_access_changed(space_id));
        }
    }

    /// Gives an account a password made up here, and ends whatever it was signed in
    /// to. The answer is the only time it can be read.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `user_not_found` or `deleted_user_password_reset`.
    pub async fn reset_password(&self, admin_id: UserId, user_id: UserId) -> Result<String> {
        self.require_admin(admin_id)?;
        let account = self.facts.account(user_id).ok_or(ErrorCode::UserNotFound)?;
        if account.is_deleted {
            return Err(ErrorCode::DeletedUserPasswordReset.into());
        }

        let password =
            BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; TEMPORARY_PASSWORD_BYTES]>());
        self.replace_password(user_id, password.clone()).await?;
        Ok(password)
    }

    /// Deletes somebody else's account.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `admin_cannot_delete_self`, `user_not_found`,
    /// `user_already_deleted`, or `user_owns_spaces` and which.
    pub async fn delete_somebody(&self, admin_id: UserId, user_id: UserId) -> Result<()> {
        self.require_admin(admin_id)?;
        if user_id == admin_id {
            return Err(ErrorCode::AdminCannotDeleteSelf.into());
        }
        let account = self.facts.account(user_id).ok_or(ErrorCode::UserNotFound)?;
        if account.is_deleted {
            return Err(ErrorCode::UserAlreadyDeleted.into());
        }

        self.delete_account(user_id).await.map_err(|failure| {
            // The usual text speaks to the owner.
            match failure {
                Failure::Refused(refusal)
                    if refusal.code == ErrorCode::AccountDeletionBlockedOwnedSpaces =>
                {
                    Failure::Refused(Refusal {
                        code: ErrorCode::UserOwnsSpaces,
                        ..refusal
                    })
                }
                other => other,
            }
        })
    }
}

fn has_role(connection: &Connection, user_id: UserId) -> Result<bool> {
    let has_role = connection
        .prepare_cached("SELECT 1 FROM users WHERE id = ?1 AND is_admin = 1 AND is_deleted = 0")?
        .exists([user_id])?;
    Ok(has_role)
}

/// Whether a person is left who can administer the instance. Bots do not count: none
/// of them opens the settings.
fn find(
    connection: &Connection,
    query: &AccountQuery,
    page: u32,
    page_size: u32,
) -> Result<(Vec<ProfileRow>, i64), StoreError> {
    let text = query.q.as_deref().map(str::trim);
    let pattern = text.filter(|text| !text.is_empty()).map(containing);
    let filter = named_params! {
        ":deleted": query.show_deleted.as_deref() == Some("true"),
        ":pattern": pattern,
        ":role": query.role,
        ":after": query.joined_after,
        ":before": query.joined_before,
    };
    let total = connection
        .prepare(&format!("SELECT count(*) FROM users WHERE {FILTER}"))?
        .query_row(filter, |row| row.get(0))?;

    let order = match query.sort.as_deref() {
        Some("oldest") => "users.created_at, users.id",
        Some("az") => "users.username",
        Some("za") => "users.username DESC",
        _ => "users.created_at DESC, users.id DESC",
    };
    let skipped = u64::from(page - 1) * u64::from(page_size);
    let rows = connection
        .prepare(&format!(
            "SELECT {PROFILE_COLUMNS} FROM users WHERE {FILTER} ORDER BY {order} LIMIT {page_size} OFFSET {skipped}"
        ))?
        .query_map(filter, |row| ProfileRow::read(row, 0))?
        .collect::<Result<_, _>>()?;
    Ok((rows, total))
}

/// A `LIKE` pattern for a text that contains this one, also if it has a `%`.
fn containing(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

fn number(text: Option<&str>, default: u32) -> u32 {
    text.and_then(|text| text.trim().parse().ok())
        .unwrap_or(default)
}
