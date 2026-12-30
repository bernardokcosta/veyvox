//! What is asked and answered about the channels of a space: making, changing and
//! ordering them, what they change about permissions, and what to be told about them.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{CategoryId, ConversationId, RoleId, UserId},
    permissions::{OverrideTarget, Permissions},
};

use crate::{NotificationLevel, Patch};

/// Audio qualities of a voice channel, in kbit/s.
pub const BITRATES: [i64; 3] = [64, 128, 256];

/// `POST /spaces/{id}/channels`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateChannel {
    #[serde(default)]
    pub name: String,
    /// Checked by hand, for a refusal that says what is wrong.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub topic: Option<String>,
    pub category_id: Option<CategoryId>,
}

/// `PATCH /channels/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct EditChannel {
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub topic: Patch<String>,
    pub position: Option<i64>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub category_id: Patch<CategoryId>,
    pub voice_bitrate_kbps: Option<i64>,
}

/// Who is listed next to a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewers {
    /// The channel.
    pub channel_id: ConversationId,
    /// Everybody who can be in it.
    pub user_ids: Vec<UserId>,
}

/// `POST /spaces/{id}/categories`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateCategory {
    #[serde(default)]
    pub name: String,
}

/// `PATCH /categories/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct EditCategory {
    pub name: Option<String>,
    pub position: Option<i64>,
}

/// `PATCH /spaces/{id}/channel-layout`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewLayout {
    pub channels: Option<Vec<ChannelPlace>>,
    pub categories: Option<Vec<CategoryPlace>>,
}

/// Where a channel goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChannelPlace {
    pub id: ConversationId,
    pub position: i64,
    pub category_id: Option<CategoryId>,
}

/// Where a category goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CategoryPlace {
    pub id: CategoryId,
    pub position: i64,
}

/// An override as somebody who manages roles sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    /// The channel it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<ConversationId>,
    /// Or the category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<CategoryId>,
    /// Whom it is for.
    #[serde(flatten)]
    pub target: Target,
    /// What it grants.
    pub allow: Permissions,
    /// What it takes away.
    pub deny: Permissions,
    /// To be sent with a change, so that nobody overwrites what they did not see.
    pub version: String,
}

/// Whom an override is for, as JSON has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "targetType", content = "targetId", rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Target {
    Role(RoleId),
    Member(UserId),
}

impl From<OverrideTarget> for Target {
    fn from(target: OverrideTarget) -> Self {
        match target {
            OverrideTarget::Role(id) => Self::Role(id),
            OverrideTarget::Member(id) => Self::Member(id),
        }
    }
}

impl From<Target> for OverrideTarget {
    fn from(target: Target) -> Self {
        match target {
            Target::Role(id) => Self::Role(id),
            Target::Member(id) => Self::Member(id),
        }
    }
}

/// `PUT /channels/{id}/overrides`, and the same of a category.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct SetOverride {
    pub target_type: String,
    pub target_id: String,
    pub allow: Option<String>,
    pub deny: Option<String>,
    /// What the editor loaded. Without it, whatever is there is replaced.
    pub version: Option<String>,
}

/// What the editor saw: of an override to delete, or of all of a channel that is to
/// follow its category.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Seen {
    pub version: Option<String>,
}

/// `PATCH` of the settings of a space or a channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditNotifications {
    /// About what. `null` leaves it to the space, or to the default.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub level: Patch<NotificationLevel>,
    /// For how long nothing at all. `null` ends that.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub mute: Patch<MuteFor>,
    /// Only for a space.
    pub suppress_everyone: Option<bool>,
    /// Only for a space.
    pub suppress_roles: Option<bool>,
}

/// How long something stays silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub enum MuteFor {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "8h")]
    EightHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "indefinite")]
    Ever,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_override_reads_what_the_server_writes() {
        let written = Override {
            channel_id: Some(ConversationId::new(4)),
            category_id: None,
            target: Target::Role(RoleId::new(9)),
            allow: Permissions::SPEAK,
            deny: Permissions::empty(),
            version: "v".to_owned(),
        };

        let json = serde_json::to_value(&written).unwrap();

        assert_eq!(json.get("targetType"), Some(&json!("role")));
        assert_eq!(json.get("targetId"), Some(&json!("9")));
        assert_eq!(json.get("categoryId"), None);
        assert_eq!(serde_json::from_value::<Override>(json).unwrap(), written);
    }

    #[test]
    fn ending_a_mute_is_a_null_and_keeping_it_is_nothing() {
        let end = EditNotifications {
            mute: Patch::Clear,
            ..EditNotifications::default()
        };

        let json = serde_json::to_value(end).unwrap();

        assert_eq!(json.get("mute"), Some(&serde_json::Value::Null));
        assert_eq!(json.get("level"), None);
    }
}
