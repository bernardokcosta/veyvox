//! The accounts of an instance, as its admins see them.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;

use crate::{Status, User};

/// Which accounts to list. What nobody can make sense of counts as not said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountQuery {
    /// Part of a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    /// From 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Accounts on a page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<String>,
    /// `true` to see what is left of deleted ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_deleted: Option<String>,
    /// `admin`, `non-admin` or `bot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The first day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined_after: Option<String>,
    /// The last day, all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined_before: Option<String>,
    /// `oldest`, `az` or `za`. Otherwise the newest are first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
}

/// An account as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
