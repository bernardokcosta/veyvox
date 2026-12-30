//! The sounds of a space. See `docs/systems/soundboard.md`.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, SpaceId, UserId};

/// The largest file of a sound, in bytes.
pub const MAX_SOUND: u64 = 20 * 1024 * 1024;
/// The longest that a space can allow, in seconds.
pub const MAX_SOUND_SECONDS: f64 = 30.0;
/// The shortest sound, in seconds.
pub const MIN_SOUND_SECONDS: f64 = 0.1;
/// The most sounds that a space can allow.
pub const MAX_SOUNDS: i64 = 100;
/// The longest name of a sound, in characters.
pub const MAX_SOUND_NAME: usize = 48;
/// Every sound has this many samples a second, one channel and 16 bits.
pub const SOUND_RATE: u32 = 48_000;

/// What a space allows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SoundboardSettings {
    pub enabled: bool,
    pub allow_member_uploads: bool,
    pub max_duration_seconds: f64,
    pub max_sounds: i64,
}

impl Default for SoundboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_member_uploads: true,
            max_duration_seconds: MAX_SOUND_SECONDS,
            max_sounds: MAX_SOUNDS,
        }
    }
}

/// A sound of a space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Sound {
    pub id: ItemId,
    pub space_id: SpaceId,
    pub uploader_id: UserId,
    pub name: String,
    pub emoji: String,
    /// The name of the uploaded file.
    pub filename: String,
    pub duration_seconds: f64,
    pub created_at: i64,
}

/// All sounds of a space, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Soundboard {
    pub settings: SoundboardSettings,
    pub sounds: Vec<Sound>,
}

/// What people see of a sound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct SoundLabel {
    pub name: String,
    pub emoji: String,
}

/// A sound on its way to the server.
#[derive(Clone, Serialize, Deserialize)]
pub struct SoundUpload {
    /// What people see of it.
    #[serde(flatten)]
    pub label: SoundLabel,
    /// The WAV file in base64.
    pub audio: String,
}
