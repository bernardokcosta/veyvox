use veyvox_domain::ids::UserId;
use veyvox_protocol::{OwnSettings, Status, User};
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row};

use crate::{Result, presence::Presence};

/// Columns of [`ProfileRow::read`], of the table `users`. In a join, `users` keeps
/// its name.
pub const PROFILE_COLUMNS: &str = "users.id, users.username, users.display_name, users.avatar, users.banner, \
    users.accent_color, users.avatar_color, users.bio, users.custom_status, users.is_admin, users.is_deleted, \
    users.is_bot, users.discoverable, users.profile_updated_at, users.created_at, users.show_activity, \
    users.developer_mode, users.direct_connections, users.error_reports";

/// How many columns that is, for what follows them.
pub const PROFILE_WIDTH: usize = 19;

const DELETED_NAME: &str = "Deleted User";

/// An account as it is stored, without what must not leave the server.
///
/// Whether somebody is there is not stored, so a row becomes a [`User`] outside of
/// the database, with [`ProfileRow::view`].
#[derive(Debug, Clone)]
pub struct ProfileRow {
    user: User,
    own: OwnSettings,
}

impl ProfileRow {
    /// Reads [`PROFILE_COLUMNS`], the first of which is column `at`.
    ///
    /// # Errors
    ///
    /// Fails if the columns are others.
    pub fn read(row: &Row<'_>, at: usize) -> rusqlite::Result<Self> {
        let is_deleted = row.get(at + 10)?;
        let mut user = User {
            id: row.get(at)?,
            username: row.get(at + 1)?,
            display_name: row.get(at + 2)?,
            avatar: row.get(at + 3)?,
            banner: row.get(at + 4)?,
            accent_color: row.get(at + 5)?,
            avatar_color: row.get(at + 6)?,
            bio: row.get(at + 7)?,
            status: Status::Offline,
            custom_status: row.get(at + 8)?,
            is_admin: row.get(at + 9)?,
            is_deleted,
            is_bot: row.get(at + 11)?,
            discoverable: row.get(at + 12)?,
            profile_updated_at: row.get::<_, Option<i64>>(at + 13)?.unwrap_or_default(),
            created_at: row.get(at + 14)?,
            own: None,
        };
        let mut own = OwnSettings {
            show_activity: row.get(at + 15)?,
            developer_mode: row.get(at + 16)?,
            direct_connections: row.get(at + 17)?,
            error_reports: row.get(at + 18)?,
        };

        if is_deleted {
            user = anonymous(user.id, user.created_at);
            own = OwnSettings {
                show_activity: false,
                developer_mode: false,
                direct_connections: false,
                error_reports: false,
            };
        }
        Ok(Self { user, own })
    }

    /// The account with this id.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn load(connection: &Connection, user_id: UserId) -> Result<Option<Self>> {
        let row = connection
            .prepare_cached(&format!(
                "SELECT {PROFILE_COLUMNS} FROM users WHERE id = ?1"
            ))?
            .query_row([user_id], |row| Self::read(row, 0))
            .optional()?;
        Ok(row)
    }

    /// Its id.
    #[must_use]
    pub const fn id(&self) -> UserId {
        self.user.id
    }

    /// Whether nobody uses it any more.
    #[must_use]
    pub const fn is_deleted(&self) -> bool {
        self.user.is_deleted
    }

    /// The name it shows: its display name, or the one it signs in with.
    #[must_use]
    pub fn shown_name(&self) -> &str {
        self.user.shown_name()
    }

    /// As others see it.
    #[must_use]
    pub fn view(self, presence: &Presence) -> User {
        let status = if self.user.is_deleted {
            Status::Offline
        } else {
            presence.status(self.user.id)
        };
        User {
            status,
            ..self.user
        }
    }

    /// As its owner sees it.
    #[must_use]
    pub fn own_view(self, presence: &Presence) -> User {
        let own = Some(self.own);
        User {
            own,
            ..self.view(presence)
        }
    }
}

/// What is left of a deleted account: that there was one.
fn anonymous(id: UserId, created_at: i64) -> User {
    User {
        id,
        username: DELETED_NAME.to_owned(),
        display_name: None,
        avatar: None,
        banner: None,
        accent_color: None,
        avatar_color: None,
        bio: None,
        status: Status::Offline,
        custom_status: None,
        is_admin: false,
        is_deleted: true,
        is_bot: false,
        discoverable: false,
        profile_updated_at: 0,
        created_at,
        own: None,
    }
}
