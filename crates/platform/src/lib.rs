//! What the app asks of Windows, macOS and Linux besides its window.
//!
//! Every part does the same thing on each of them, or says that it cannot. Nothing here
//! knows what the app shows: [`tray`] has lines to choose, [`notices`] a title and a text,
//! and [`keys`] things that begin and end. The program `veyvox-desktop` brings it together
//! with the user interface.

pub mod autostart;
pub mod badge;
pub mod frame;
pub mod identity;
pub mod instance;
pub mod keys;
pub mod links;
pub mod looks;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod mouse;
pub mod notices;
pub mod pictures;
pub mod power;
pub mod registration;
#[cfg_attr(windows, path = "system/windows/mod.rs")]
#[cfg_attr(target_os = "linux", path = "system/linux/mod.rs")]
#[cfg_attr(target_os = "macos", path = "system/macos/mod.rs")]
mod system;
pub mod tray;
#[cfg(target_os = "linux")]
pub mod wayland;
