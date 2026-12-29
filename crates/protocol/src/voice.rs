use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, UserId};

/// The game room somebody in a call has open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VoiceGame {
    /// Which game.
    pub game_id: String,
    /// Which of its rooms.
    pub room_id: String,
    /// What the game is called. Filled in by the server.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional = false))]
    pub name: String,
}

/// What somebody in a call has switched on and off.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct VoiceStatus {
    pub is_muted: bool,
    pub is_deafened: bool,
    pub is_camera_on: bool,
    pub is_screen_sharing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub game: Option<VoiceGame>,
}

/// What moderators and permissions impose on somebody in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct VoiceRestriction {
    pub space_muted: bool,
    pub space_deafened: bool,
    pub permission_muted: bool,
}

/// Whether a direct call was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum CallState {
    Ringing,
    Active,
}

/// A direct call that is going on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ActiveCall {
    pub dm_channel_id: ConversationId,
    pub caller_id: UserId,
    pub participants: Vec<UserId>,
    pub started_at: i64,
    pub state: CallState,
    /// When it ends unless the other one comes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub waiting_until: Option<i64>,
}

/// What somebody did with a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum VoiceAction {
    Join,
    Leave,
}

/// Why the server took somebody out of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceEnd {
    /// The account is in a call with another session now.
    Displaced,
    /// It may not enter this one.
    Rejected,
}
