//! What is done to the voice of a microphone, and what is found out about voices.
//!
//! It is the same in the app and in a browser, where it runs on the thread of the sound. It
//! touches no device and allocates nothing after its start. Everything is 48 kHz.
//!
//! [`Chain`] puts the parts together: isolation comes first, then the volume, then the gate,
//! so that the level that opens the gate is the one others would hear.

mod chain;
mod cleaner;
mod deep;
mod flow;
mod gate;
mod isolation;
mod level;
mod limit;
mod ramp;
mod speech;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod volume;

use std::time::Duration;

pub use crate::{
    chain::{Chain, Heard, Setup},
    cleaner::Cleaner,
    deep::{Deep, MODEL, Unreadable},
    flow::Flow,
    gate::{Gate, GateSetup, Level},
    isolation::Isolation,
    level::{QUIETEST, SPEAKING, decibels, mean_square},
    limit::Limiter,
    ramp::Ramp,
    speech::{Judge, LOOK_EVERY, Meter, Speech},
    volume::{Volume, gain},
};

/// Samples per second.
pub const RATE: u32 = 48_000;
/// Samples of a piece.
pub const PIECE: usize = 480;
/// How long a piece is.
pub const PIECE_TIME: Duration = Duration::from_millis(10);
