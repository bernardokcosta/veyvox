//! What is asked and answered about webhooks. See `docs/systems/webhooks.md`.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, ItemId};

use crate::Patch;

/// How many webhooks a channel can have.
pub const MAX_WEBHOOKS: usize = 15;

/// A webhook, for whoever manages them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Webhook {
    /// Its id.
    pub id: ItemId,
    /// Where it writes.
    pub channel_id: ConversationId,
    /// As whom it writes.
    pub name: String,
    /// The picture beside that.
    pub avatar: Option<String>,
    /// When it was made.
    pub created_at: i64,
    /// Whether its address works.
    pub active: bool,
}

/// A webhook and its token, which nobody can read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct IssuedWebhook {
    pub webhook: Webhook,
    pub token: String,
}

/// `{"webhooks":[…]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Webhooks {
    pub webhooks: Vec<Webhook>,
}

/// `POST /channels/:id/webhooks`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewWebhook {
    pub name: String,
    pub avatar: Option<String>,
}

/// `PATCH /channels/:id/webhooks/:id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeWebhook {
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub avatar: Patch<String>,
}
