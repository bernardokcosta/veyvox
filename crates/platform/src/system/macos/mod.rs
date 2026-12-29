//! macOS.

pub(crate) mod autostart;
pub(crate) mod badge;
mod icon;
#[path = "../socket.rs"]
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod looks;
pub(crate) mod notices;
pub(crate) mod power;
pub(crate) mod registration;
#[path = "../tray_icon.rs"]
pub(crate) mod tray;

use objc2_foundation::NSBundle;

/// Whether this is the app that somebody installed. Much of the system answers only that.
fn is_bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}
