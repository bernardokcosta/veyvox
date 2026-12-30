//! What a computer has that can be used in a call.

use serde::{Deserialize, Serialize};

/// Something the engine is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Question {
    /// The answer is [`Devices`], and again whenever they change.
    Devices,
    /// The answer is a list of [`Shareable`].
    Shareables,
    /// Lets the system ask the person whether the app may hear them. The answer is
    /// [`Devices`].
    Microphone,
}

/// What the person or the system says about the use of a device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Leave {
    /// Where nobody is asked, that is what it is.
    #[default]
    Given,
    /// Nobody was asked yet. Until then a browser does not say what there is.
    Unasked,
    /// Only the settings of the system or the browser change that, or trying again.
    Refused,
}

/// Who decides which speakers are used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeakersBy {
    /// Whoever uses the app.
    #[default]
    Person,
    /// The system, because this browser cannot.
    System,
    /// The system, and it has its own place to choose them.
    SystemAlone,
}

/// A microphone, speakers or a camera.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Stays the same when the computer starts again.
    pub id: String,
    /// What the system calls it.
    pub name: String,
}

/// A side of a phone. Phones pick a camera by it, so that it is the id of one there: their
/// lists name every lens apart, and the ids of those do not stay the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Shows whoever holds it, and that as a mirror does.
    Front,
    /// Shows what they look at.
    Back,
}

impl Side {
    /// The side that the id of a camera stands for, if it is one.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        [Self::Front, Self::Back]
            .into_iter()
            .find(|side| side.id() == id)
    }

    /// The id, which is what browsers call it.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Front => "user",
            Self::Back => "environment",
        }
    }
}

/// All that can be chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    /// Microphones.
    pub microphones: Vec<Device>,
    /// Which of them the system uses, by its id.
    pub default_microphone: Option<String>,
    /// Whether it may be used.
    #[serde(default)]
    pub microphone_leave: Leave,
    /// Speakers.
    pub speakers: Vec<Device>,
    /// Who chooses among them.
    #[serde(default)]
    pub speakers_by: SpeakersBy,
    /// Cameras.
    pub cameras: Vec<Device>,
    /// Whether they may be used.
    #[serde(default)]
    pub camera_leave: Leave,
    /// Whether a screen can be shared at all. `None` until the engine said it.
    #[serde(default)]
    pub shares_screen: Option<bool>,
    /// Whether the system asks the person what to share, instead of the app.
    pub system_asks: bool,
    /// Whether bright colours can be brought into the usual range before they are sent.
    /// `None` until the engine said it.
    pub makes_sdr: Option<bool>,
}

/// A screen or a window that can be shared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shareable {
    /// Which one. Only until it is closed.
    pub id: String,
    /// The title of a window, nothing for a screen.
    pub name: String,
    /// Whether it is a whole screen.
    pub is_screen: bool,
    /// What is on it, as a `data:` address.
    pub thumbnail: Option<String>,
    /// What its program looks like, as a `data:` address.
    pub icon: Option<String>,
}
