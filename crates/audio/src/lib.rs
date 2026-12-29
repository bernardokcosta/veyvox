//! Microphones, speakers and sound of a computer.
//!
//! Everything here is 48 kHz and comes in pieces of 10 ms, whatever the devices do.
//! [`Microphone`] and [`Speakers`] open devices, [`Loopback`] hears what the computer plays,
//! [`devices`] knows which ones there are. [`mix`] works on sound and touches no device; what
//! is done to a voice is in `veyvox-voice`. Nothing here knows calls: `veyvox-rtc` brings the two together.
//!
//! Each open device has a thread of its own, on which the caller is asked for sound or gets
//! it. It must not wait for anything there.

pub mod devices;
pub mod file;
mod intake;
mod loopback;
mod microphone;
pub mod mix;
mod outlet;
mod problem;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod processes;
mod resample;
mod speakers;
mod stereo;
#[cfg_attr(target_os = "android", path = "system/android/mod.rs")]
#[cfg_attr(windows, path = "system/windows/mod.rs")]
#[cfg_attr(target_os = "linux", path = "system/linux/mod.rs")]
#[cfg_attr(target_os = "macos", path = "system/macos/mod.rs")]
mod system;
mod tempo;
#[cfg(not(target_os = "android"))]
mod together;
mod worker;

pub use loopback::{Loopback, ProcessId};
pub use microphone::{Heard, Microphone};
pub use problem::Problem;
pub use resample::at_our_rate;
pub use speakers::{Played, Purpose, Speakers};
pub use stereo::ToStereo;
pub use tempo::Tempo;
#[doc(no_inline)]
pub use veyvox_voice::{PIECE, PIECE_TIME, RATE};

/// A piece with one channel.
pub type MonoPiece = [f32; PIECE];
/// A piece with two channels, left and right in turn.
pub type StereoPiece = [f32; 2 * PIECE];
