//! Sounds of the app itself. The engine plays them, so that they are never part of a shared
//! screen, and come out where the call does.

use serde::{Deserialize, Serialize};

/// A sound that tells something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "see docs/systems/sounds.md")]
pub enum Cue {
    CallCalling,
    CallRinging,
    CameraOff,
    CameraOn,
    Deafen,
    Disconnect,
    FilterOff,
    FilterOn,
    Message,
    Mute,
    StreamEnded,
    StreamStarted,
    StreamUserJoined,
    StreamUserLeft,
    Undeafen,
    Unmute,
    UserJoin,
    UserLeave,
}

/// What is played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clip {
    /// A sound of the app.
    Cue(Cue),
    /// A short tone, to hear whether the speakers work.
    Tone,
    /// A WAV file on this computer.
    File(String),
}

/// A sound to play once, or until it is stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    /// Comes back when it is over. A sound with the number of another replaces it.
    pub id: u32,
    /// What.
    pub clip: Clip,
    /// In percent, at most 200.
    pub volume: u16,
    /// Whether it begins again when it is over.
    pub repeats: bool,
    /// Where, if no call decides it. `None` for the speakers of the system.
    pub device: Option<String>,
}
