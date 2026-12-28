//! Links that let somebody sign up while registration is closed.

use veyvox_domain::ids::{ItemId, UserId};
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row};

use crate::{Result, clock};

const TOKEN_LENGTH: usize = 22;

/// Whether an invite can still be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InviteStatus {
    /// It can.
    Active,
    /// Its time is over.
    Expired,
    /// It was used as often as allowed.
    Exhausted,
    /// Somebody took it back.
    Revoked,
}

/// An invite as it is stored.
#[derive(Debug, Clone)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Invite {
    pub id: ItemId,
    pub token: String,
    pub name: String,
    pub created_by: UserId,
    pub max_uses: Option<i64>,
    pub used_count: i64,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

impl Invite {
    /// The columns [`Invite::read`] reads.
    pub const COLUMNS: &'static str = "invite_links.id, invite_links.token, invite_links.name, \
        invite_links.created_by, invite_links.max_uses, invite_links.used_count, invite_links.expires_at, \
        invite_links.revoked_at, invite_links.created_at";

    /// Reads [`Invite::COLUMNS`] from the start of the row.
    ///
    /// # Errors
    ///
    /// Fails if the columns are others.
    pub fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            token: row.get(1)?,
            name: row.get(2)?,
            created_by: row.get(3)?,
            max_uses: row.get(4)?,
            used_count: row.get(5)?,
            expires_at: row.get(6)?,
            revoked_at: row.get(7)?,
            created_at: row.get(8)?,
        })
    }

    /// The invite with this token.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn find(connection: &Connection, token: &str) -> Result<Option<Self>> {
        if token.len() != TOKEN_LENGTH {
            return Ok(None);
        }

        let invite = connection
            .prepare_cached(&format!(
                "SELECT {} FROM invite_links WHERE token = ?1",
                Self::COLUMNS
            ))?
            .query_row([token], Self::read)
            .optional()?;
        Ok(invite)
    }

    /// Whether it can still be used.
    #[must_use]
    pub fn status(&self) -> InviteStatus {
        if self.revoked_at.is_some() {
            InviteStatus::Revoked
        } else if self
            .expires_at
            .is_some_and(|expires_at| expires_at < clock::now())
        {
            InviteStatus::Expired
        } else if self.max_uses.is_some_and(|max| self.used_count >= max) {
            InviteStatus::Exhausted
        } else {
            InviteStatus::Active
        }
    }
}
