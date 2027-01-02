//! What the rules of a call and the engine that carries it say to each other.
//!
//! The engine is another process on a computer, so that a graphics driver that fails does
//! not take the app with it, and the browser's own WebRTC in a page. It decides nothing:
//! it opens devices and connections, encodes and plays.
//!
//! Everything that belongs to one start of the media carries the number of its link, so
//! that nothing late reaches the next one. What devices should do is always told as a
//! whole ([`Setup`]), so that an engine that was started again only has to be told once.

mod devices;
mod link;
mod report;
mod setup;
mod show;
mod sound;

pub use devices::*;
pub use link::*;
pub use report::*;
use serde::{Deserialize, Serialize};
pub use setup::*;
pub use show::*;
pub use sound::*;
use veyvox_domain::ids::UserId;

/// What the engine is told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", content = "order", rename_all = "snake_case")]
pub enum EngineOrder {
    /// The connections of a call.
    Link(Link, LinkOrder),
    /// What every device should do from now on.
    Setup(Box<Setup>),
    /// What there is on this computer.
    Question(Question),
    /// Everything that is looked at from now on.
    Draw(Vec<Drawn>),
    /// Whether [`EngineNews::Level`] is wanted.
    Measure(bool),
    /// Whether [`EngineNews::Report`] is wanted.
    Inspect(bool),
    /// Plays a sound.
    Play(Playing),
    /// Changes how loud a sound is, in percent.
    PlayAt(u32, u16),
    /// Ends a sound, by its number.
    Hush(u32),
}

/// What the engine says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", content = "news", rename_all = "snake_case")]
pub enum EngineNews {
    /// The connections of a call.
    Link(Link, LinkNews),
    /// A device.
    Capture(CaptureNews),
    /// Who speaks at the moment.
    Speaking {
        /// Whether this client does.
        own: bool,
        /// Who else does.
        others: Vec<UserId>,
    },
    /// How the connections of a call do, about once a second.
    Counters(Link, Counters),
    /// Everything about them, as often. Only while somebody wants to know it.
    Report(Link, Report),
    /// What can be chosen on this computer.
    Devices(Devices),
    /// What can be shared at the moment.
    Shareables(Vec<Shareable>),
    /// How loud the microphone is, about 30 times a second.
    Level {
        /// In dBFS.
        decibels: f32,
        /// Whether that is a voice.
        is_voice: bool,
    },
    /// Where the pictures of a view are from now on, or that there are none any more.
    Placed(View, Option<Place>),
    /// How large the pictures of a view are before they are made to fit, whenever that changes.
    /// Comes before their place, and only from an engine that makes them fit.
    Whole {
        /// Whose they are.
        view: View,
        /// How wide.
        width: u32,
        /// How high.
        height: u32,
    },
    /// There are new pictures of these.
    Pictures(Vec<View>),
    /// A sound is over, or could not be played.
    Played {
        /// The number it was given.
        id: u32,
        /// Whether it was heard.
        was_heard: bool,
    },
}

#[cfg(test)]
mod tests;
