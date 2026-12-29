//! What somebody chose for their calls. It is kept on the device.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;

use crate::{
    quality::{CameraChoice, ScreenChoice},
    watch::Receive,
};

/// As loud as it arrives.
pub const FULL_VOLUME: u16 = 100;
/// The loudest anything can be set to.
pub const MOST_VOLUME: u16 = 200;
/// The quietest and the loudest a gate can be set to, in dBFS.
pub const GATE_RANGE: (f32, f32) = (-100.0, 0.0);

/// How calls sound and look for this person, on this device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are chosen independently"
)]
pub struct CallSettings {
    /// The microphone. `None` for the one of the system.
    pub microphone: Option<String>,
    /// The speakers. `None` for those of the system.
    pub speakers: Option<String>,
    /// The camera. `None` for any.
    pub camera: Option<String>,
    /// How loud the microphone is, in percent.
    pub input_volume: u16,
    /// How loud everything is, in percent.
    pub output_volume: u16,
    /// Takes out what the speakers play.
    pub echo_cancellation: bool,
    /// Brings quiet and loud voices to the same level.
    pub auto_gain_control: bool,
    /// Takes out what is not a voice.
    pub noise_suppression: bool,
    /// Whether what is quieter than `gate_threshold_db` is not sent.
    pub gate: bool,
    /// In dBFS.
    pub gate_threshold_db: f32,
    /// How a camera is sent.
    pub camera_quality: CameraChoice,
    /// How a screen is shared.
    pub screen: ScreenChoice,
    /// What was shared last.
    pub last_screen: Option<String>,
    /// How many pictures of others are received.
    pub receive: Receive,
    /// How loud people are, in percent, where that is not 100.
    pub volumes: BTreeMap<UserId, u16>,
    /// Whether shared screens are quieter while somebody speaks.
    pub attenuation: bool,
    /// How much, in percent.
    pub attenuation_strength: u8,
}

impl CallSettings {
    /// How loud somebody is, in percent.
    #[must_use]
    pub fn volume_of(&self, user_id: UserId) -> u16 {
        self.volumes.get(&user_id).copied().unwrap_or(FULL_VOLUME)
    }

    /// Makes somebody louder or quieter. Only what is not usual is kept.
    pub fn set_volume_of(&mut self, user_id: UserId, volume: u16) {
        if volume == FULL_VOLUME {
            self.volumes.remove(&user_id);
        } else {
            self.volumes.insert(user_id, volume.min(MOST_VOLUME));
        }
    }
}

impl Default for CallSettings {
    fn default() -> Self {
        Self {
            microphone: None,
            speakers: None,
            camera: None,
            input_volume: FULL_VOLUME,
            output_volume: FULL_VOLUME,
            echo_cancellation: true,
            auto_gain_control: true,
            noise_suppression: true,
            gate: false,
            gate_threshold_db: -50.0,
            camera_quality: CameraChoice::default(),
            screen: ScreenChoice::default(),
            last_screen: None,
            receive: Receive::default(),
            volumes: BTreeMap::new(),
            attenuation: false,
            attenuation_strength: 50,
        }
    }
}
