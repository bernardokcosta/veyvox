//! The links that let somebody sign up while registration is closed.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, UserId};

use crate::Patch;

/// Whether an invite can still be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

/// An invite as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewInvite {
    pub name: String,
    pub max_uses: Option<i64>,
    pub expires_at: Option<i64>,
}

/// `PATCH /admin/invites/{id}`, and what goes with taking one back into use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeInvite {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub max_uses: Patch<i64>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub expires_at: Patch<i64>,
}

/// An invite that can be used again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reinstated {
    /// The invite.
    pub invite: InviteSummary,
    /// Whether it has another link now, because the old one was revoked.
    pub token_rotated: bool,
}

/// Somebody who signed up with an invite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
