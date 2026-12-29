//! The rules of a call on the side of a client: what is sent and how, what is watched and
//! how large, and what is done when something breaks.
//!
//! It knows no system, no network and no clock, so it runs in an app and in a page, and
//! its tests need neither. What carries the sound is the [`engine`].
//!
//! See `docs/systems/voice.md`.

mod asks;
pub mod engine;
pub mod inspection;
pub mod media;
pub mod negotiation;
pub mod player;
pub mod quality;
pub mod session;
pub mod settings;
mod shares;
mod timers;
mod watch;

pub use watch::Receive;
