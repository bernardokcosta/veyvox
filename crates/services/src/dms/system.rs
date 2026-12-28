//! What the server writes into a conversation about the conversation itself.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::ServerEvent;
use veyvox_store::Write;

use super::invite::SpaceSnapshot;
use crate::{App, Failure, Result, hub::Audience};

/// The content of a system message. Clients turn it into a sentence in their own
/// language, so the names are those of the moment it happened.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "event",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum SystemEvent {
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
pub(crate) enum CallStatus {
    Ringing,
    Active,
    Ended,
    Missed,
    Rejected,
    Cancelled,
}

/// Why somebody is no longer in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Removal {
    /// They left.
    Leave,
    /// Its owner removed them.
    Kick,
}

impl SystemEvent {
    /// As it is stored.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written as JSON.
    pub(crate) fn content(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|error| Failure::Broken(error.to_string()))
    }
}

impl App {
    /// Writes a system message in the name of `author` and shows it to `readers`.
    pub(super) fn note(
        &self,
        write: &mut Write<'_>,
        id: ConversationId,
        author: UserId,
        event: &SystemEvent,
        readers: &[UserId],
    ) -> Result<()> {
        let message = self.write_system_message(write, id, author, event.content()?)?;
        self.announce(
            write,
            Audience::Users(readers.to_vec()),
            ServerEvent::DmMessageCreated { message },
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_is_stored_as_clients_read_it() {
        let removed = SystemEvent::MemberRemoved {
            target_user_id: UserId::new(7),
            target_display_name: "Bob".to_owned(),
            reason: Removal::Kick,
        };

        assert_eq!(
            removed.content().unwrap(),
            r#"{"event":"member_removed","targetUserId":"7","targetDisplayName":"Bob","reason":"kick"}"#
        );
        assert_eq!(
            SystemEvent::IconChanged.content().unwrap(),
            r#"{"event":"icon_changed"}"#
        );
    }
}
