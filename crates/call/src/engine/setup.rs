//! What the devices of this computer should do in a call.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;

use crate::quality::CapturePlan;

/// Everything the devices should do. What is left out is closed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// The microphone.
    pub microphone: Option<MicrophoneSetup>,
    /// What is heard. `None` closes the speakers.
    pub speakers: Option<SpeakerSetup>,
    /// The camera.
    pub camera: Option<CameraSetup>,
    /// The shared screen or window.
    pub screen: Option<ScreenSetup>,
}

/// How the microphone is used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are switched independently"
)]
pub struct MicrophoneSetup {
    /// Another number asks for it to be opened again.
    pub turn: u32,
    /// `None` for the one of the system.
    pub device: Option<String>,
    /// It is open, and only silence leaves it.
    pub is_silenced: bool,
    /// In percent.
    pub volume: u16,
    /// Takes out what the speakers play.
    pub cancels_echo: bool,
    /// Takes out what is always there. Not needed with `isolates_voice`.
    pub suppresses_noise: bool,
    /// Brings quiet and loud voices to the same level.
    pub levels: bool,
    /// Takes out everything that is not a voice.
    pub isolates_voice: bool,
    /// Lets nothing through that is quieter, in dBFS.
    pub gate: Option<f32>,
}

/// How others are heard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerSetup {
    /// `None` for the one of the system.
    pub device: Option<String>,
    /// In percent. Nothing is heard at 0.
    pub volume: u16,
    /// Voices that are not as loud as they arrive, in percent.
    pub voices: BTreeMap<UserId, u16>,
    /// The same for what is heard on shared screens.
    pub shares: BTreeMap<UserId, u16>,
    /// How much quieter shared screens are while somebody speaks, in percent.
    pub attenuation: u8,
}

/// How the camera is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraSetup {
    /// Comes back with every news about it.
    pub turn: u32,
    /// `None` for any.
    pub device: Option<String>,
    /// How large.
    pub capture: CapturePlan,
}

/// What is shared, and how it is captured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenSetup {
    /// Comes back with every news about it.
    pub turn: u32,
    /// Which screen or window, by the id the engine gave it. `None` where the system asks
    /// the person itself.
    pub shown: Option<String>,
    /// How large.
    pub capture: CapturePlan,
    /// Whether it is something to read rather than movement.
    pub is_text: bool,
    /// Brings bright colours into the usual range.
    pub is_sdr: bool,
    /// Whether what is heard on this computer is captured too, without the call itself.
    pub has_sound: bool,
}

/// Why a device cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Problem {
    /// The system or the person does not allow it.
    Denied,
    /// The person was asked what it should be, and chose nothing.
    Cancelled,
    /// It is not there, or not any more.
    Missing,
    /// Something else uses it.
    Busy,
    /// Anything else.
    Failed,
}

/// What the engine says about devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[expect(missing_docs, reason = "the fields are those of the setup")]
pub enum CaptureNews {
    /// The microphone can be sent.
    MicrophoneOpened { turn: u32 },
    /// It could not be opened, or is gone.
    MicrophoneFailed { turn: u32, problem: Problem },
    /// The camera has pictures of this size.
    CameraOpened { turn: u32, width: u32, height: u32 },
    /// It could not be opened, or is gone.
    CameraFailed { turn: u32, problem: Problem },
    /// The screen has pictures of this size. Said again when the size of a window changes.
    ScreenOpened { turn: u32, width: u32, height: u32 },
    /// It could not be captured, or the window is closed.
    ScreenFailed { turn: u32, problem: Problem },
    /// What is heard on this computer can be sent.
    SoundOpened { turn: u32 },
    /// It cannot, or not any more.
    SoundFailed { turn: u32 },
}

/// How the connections of a call do. Numbers that count up do so for as long as the link lasts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Counters {
    /// The way to the server and back, in milliseconds. `None` until it was measured.
    pub round_trip_ms: Option<u32>,
    /// Packets that arrived.
    pub received: u64,
    /// Packets that did not.
    pub lost: u64,
    /// How many of the sent ones do not arrive at the moment, in percent, where most are lost.
    pub sent_lost_percent: Option<f32>,
    /// What the upload is believed to carry.
    pub upload_kbps: Option<u32>,
    /// Bytes of pictures that were sent.
    pub picture_bytes: u64,
    /// Whether the computer is too slow to encode the shared screen. `None` while nothing of
    /// it is encoded.
    pub is_share_overloaded: Option<bool>,
    /// Pictures of the shared screen that were encoded, in all sizes.
    pub share_pictures: u64,
    /// How long all of them took together, in milliseconds.
    pub share_encode_ms: u64,
    /// Pictures of the shared screen that there were to encode.
    pub share_given: u64,
    /// How many of those were encoded in the size that has most of them.
    pub share_shown: u64,
}
