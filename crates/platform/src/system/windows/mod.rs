//! Windows.

pub(crate) mod autostart;
pub(crate) mod badge;
pub(crate) mod frame;
mod icon;
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod looks;
pub(crate) mod mouse;
pub(crate) mod notices;
pub(crate) mod power;
mod raw;
pub(crate) mod registration;
#[cfg(test)]
pub(crate) mod testing;
#[path = "../tray_icon.rs"]
pub(crate) mod tray;
