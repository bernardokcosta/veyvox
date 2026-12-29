//! What the server writes into a conversation about the conversation itself.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{MessageId, SpaceId, UserId};

/// The content of a system message, as JSON. Clients turn it into a sentence in their own
/// language, so the names are those of the moment it happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "event",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[expect(missing_docs, reason = "the names say it")]
pub enum SystemEvent {
    MemberAdded {
        target_user_id: UserId,
        target_display_name: String,
    },
    MemberRemoved {
        target_user_id: UserId,
        target_display_name: String,
        reason: Removal,
    },
    OwnerChanged {
        new_owner_id: UserId,
        new_owner_display_name: String,
    },
    NameChanged {
        old_name: Option<String>,
        new_name: Option<String>,
    },
    IconChanged,
    MessagePinned {
        message_id: MessageId,
    },
    /// Only in channels of a space, from before pokes were no messages.
    ChannelPoke {
        target_user_id: UserId,
        target_display_name: String,
    },
    SpaceInvite {
        space_id: SpaceId,
        space_instance_origin: String,
        invite_code: String,
        snapshot: SpaceSnapshot,
    },
    CallHistory {
        started_at: i64,
        connected_at: Option<i64>,
        ended_at: Option<i64>,
        status: CallStatus,
    },
}

/// How far a call is, or how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum CallStatus {
    Ringing,
    Active,
    Ended,
    Missed,
    Rejected,
    Cancelled,
    /// The server stopped meanwhile. Only versions before 2 wrote it.
    Interrupted,
}

impl CallStatus {
    /// Its name on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ringing => "ringing",
            Self::Active => "active",
            Self::Ended => "ended",
            Self::Missed => "missed",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }
}

/// Why somebody is no longer in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Removal {
    /// They left.
    Leave,
    /// Its owner removed them.
    Kick,
}

/// The space as it was when somebody was invited: whoever reads it later may not be
/// able to see the space itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SpaceSnapshot {
    pub space_name: String,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
    pub member_count: u32,
    pub description: Option<String>,
    pub instance_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_is_written_as_clients_read_it() {
        let removed = SystemEvent::MemberRemoved {
            target_user_id: UserId::new(7),
            target_display_name: "Bob".to_owned(),
            reason: Removal::Kick,
        };

        assert_eq!(
            serde_json::to_string(&removed).unwrap(),
            r#"{"event":"member_removed","targetUserId":"7","targetDisplayName":"Bob","reason":"kick"}"#
        );
        assert_eq!(
            serde_json::to_string(&SystemEvent::IconChanged).unwrap(),
            r#"{"event":"icon_changed"}"#
        );
    }

    #[test]
    fn a_status_is_called_the_same_everywhere() {
        for status in [
            CallStatus::Ringing,
            CallStatus::Active,
            CallStatus::Ended,
            CallStatus::Missed,
            CallStatus::Rejected,
            CallStatus::Cancelled,
            CallStatus::Interrupted,
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), status.as_str());
        }
    }
}
