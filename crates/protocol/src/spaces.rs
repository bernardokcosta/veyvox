//! What is asked and answered about spaces: making, changing and entering them, who is
//! in them and with which roles, and how somebody arranges theirs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::ids::{SpaceId, UserId};

use crate::{JoinRequest, Patch, SpaceFolder, SpaceLayout, User, Visibility};

/// `POST /spaces`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateSpace {
    #[serde(default)]
    pub name: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub visibility: Visibility,
    pub description: Option<String>,
}

/// `PATCH /spaces/:id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeSpace {
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub icon: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub banner: Patch<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub avatar_color: Patch<String>,
    pub visibility: Option<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub description: Patch<String>,
    /// Only the owner changes this and the next.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub owner_title: Patch<String>,
    /// A [`ChangeOwnerDisplay`]. One that cannot be read has its own refusal.
    pub owner_display: Option<Value>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub afk_channel_id: Patch<String>,
    pub afk_timeout_seconds: Option<i64>,
}

/// How long somebody can do nothing in a call before they are moved, in seconds.
pub const AFK_TIMEOUTS: [i64; 5] = [60, 300, 900, 1800, 3600];

/// How the owner wants to appear. A name that is not one of these is a mistake.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeOwnerDisplay {
    pub hoisted: Option<bool>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub color: Patch<String>,
    pub color_overrides_roles: Option<bool>,
    pub crown: Option<bool>,
    pub mentionable: Option<bool>,
}

/// `PATCH /spaces/:id/transfer-ownership`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct TransferSpace {
    pub new_owner_id: Option<String>,
}

/// The answer to `POST /spaces/:id/invite`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Invite {
    pub invite_code: String,
}

/// `POST /spaces/join` and `POST /spaces/:id/join`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct JoinSpace {
    pub invite_code: Option<String>,
}

/// What somebody with an invite sees of a space before they are in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InvitePreview {
    pub space_id: SpaceId,
    pub space_name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
    pub member_count: i64,
    pub instance_name: String,
    /// How it leads in, as it is now.
    pub visibility: Visibility,
}

/// `POST /spaces/:id/request-join`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskToJoin {
    /// What they want to say to the managers.
    pub message: Option<String>,
}

/// `PATCH /spaces/:id/join-requests/:id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Decide {
    pub action: Decision,
}

/// What a manager answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Decision {
    Accept,
    Decline,
}

/// `{"requests":[…]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct JoinRequests {
    pub requests: Vec<JoinRequest>,
}

/// `POST /spaces/:id/bans`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct BanMember {
    pub user_id: Option<String>,
    pub reason: Option<String>,
}

/// Somebody who may not come in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Ban {
    pub space_id: SpaceId,
    pub user_id: UserId,
    pub reason: Option<String>,
    pub banned_by: Option<UserId>,
    pub created_at: i64,
    pub user: Option<User>,
    pub moderator: Option<User>,
}

/// `PATCH /spaces/:id/members/:id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeMember {
    /// All their roles from now on. The managed role of a bot stays, named or not.
    pub role_ids: Option<Vec<String>>,
    /// What they are called in this space. `null` or blank: as everywhere else.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub nickname: Patch<String>,
}

/// `POST /spaces/:id/roles`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateRole {
    pub name: Option<String>,
    pub color: Option<String>,
    /// Without them: what everybody in a new space may do, as far as whoever creates
    /// the role may.
    pub permissions: Option<String>,
    pub mentionable: Option<bool>,
    pub hoisted: Option<bool>,
}

/// `PATCH /spaces/:id/roles/:id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeRole {
    pub name: Option<String>,
    pub color: Option<String>,
    /// From 1, right above the role everybody has. The others make room.
    pub position: Option<i64>,
    /// The role it goes right above, whatever `position` says: that can be from a list
    /// that is out of date.
    pub above: Option<String>,
    /// The same, right below.
    pub below: Option<String>,
    pub permissions: Option<String>,
    /// The version of the permissions the change started from.
    pub permissions_version: Option<String>,
    pub mentionable: Option<bool>,
    pub hoisted: Option<bool>,
}

impl ChangeRole {
    /// Whether it changes nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.color.is_none()
            && self.position.is_none()
            && self.above.is_none()
            && self.below.is_none()
            && self.permissions.is_none()
            && self.mentionable.is_none()
            && self.hoisted.is_none()
    }
}

/// What a client calls a folder that has no id yet starts with this.
pub const NEW_FOLDER: &str = "new:";

/// `PUT /users/@me/space-layout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeLayout {
    pub items: Vec<LayoutItem>,
    pub folders: BTreeMap<String, FolderContent>,
    pub updated_at: Option<i64>,
}

/// A place in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", content = "id")]
pub enum LayoutItem {
    /// A space.
    #[serde(rename = "s")]
    Space(SpaceId),
    /// A folder, by its id or by what the client calls a new one.
    #[serde(rename = "f")]
    Folder(String),
}

/// A folder and the spaces in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct FolderContent {
    pub name: Option<String>,
    pub color: Option<String>,
    pub space_ids: Vec<SpaceId>,
}

/// The arrangement as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Layout {
    pub items: SpaceLayout,
    pub folders: Vec<SpaceFolder>,
    pub updated_at: i64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_change_names_what_is_emptied_and_leaves_out_what_stays() {
        let change = ChangeSpace {
            icon: Patch::Clear,
            banner: Patch::Set("b.webp".to_owned()),
            ..ChangeSpace::default()
        };

        let sent = serde_json::to_value(&change).unwrap();

        assert_eq!(sent.get("icon"), Some(&Value::Null));
        assert_eq!(sent.get("banner"), Some(&json!("b.webp")));
        assert_eq!(sent.get("description"), None);
        assert_eq!(serde_json::from_value::<ChangeSpace>(sent).unwrap(), change);
    }

    #[test]
    fn a_place_in_the_sidebar_is_a_letter_and_an_id() {
        let items = [
            LayoutItem::Space(SpaceId::new(7)),
            LayoutItem::Folder("new:1".to_owned()),
        ];

        assert_eq!(
            serde_json::to_value(items).unwrap(),
            json!([{ "t": "s", "id": "7" }, { "t": "f", "id": "new:1" }]),
        );
    }
}
