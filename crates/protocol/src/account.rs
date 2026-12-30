//! What somebody changes about their own account.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::SpaceId;

use crate::{Patch, Status};

/// `PATCH /users/@me`. What is left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeAccount {
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub display_name: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub avatar: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub banner: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub accent_color: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub avatar_color: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub bio: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub custom_status: Patch<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discoverable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_activity: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct_connections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_reports: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub developer_mode: Option<bool>,
}

/// `POST /users/@me/change-password`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangePassword {
    pub current_password: String,
    pub new_password: String,
}

/// `DELETE /users/@me`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct DeleteAccount {
    pub username: String,
    pub password: String,
}

/// A space that somebody has to give away before their account can go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct OwnedSpace {
    pub id: SpaceId,
    pub name: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_changes_is_sent() {
        let change = ChangeAccount {
            bio: Patch::Clear,
            custom_status: Patch::Set("away".to_owned()),
            show_activity: Some(false),
            ..ChangeAccount::default()
        };

        assert_eq!(
            serde_json::to_value(change).unwrap(),
            json!({ "bio": null, "customStatus": "away", "showActivity": false }),
        );
    }
}
