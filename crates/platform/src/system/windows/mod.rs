//! Windows.

pub(crate) mod autostart;
pub(crate) mod badge;
mod icon;
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod looks;
pub(crate) mod notices;
pub(crate) mod power;
pub(crate) mod registration;
#[cfg(test)]
pub(crate) mod testing;
#[path = "../tray_icon.rs"]
pub(crate) mod tray;
