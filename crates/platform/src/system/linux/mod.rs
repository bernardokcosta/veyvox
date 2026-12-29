//! Linux and what is like it: a desktop that one talks to through D-Bus.

pub(crate) mod autostart;
pub(crate) mod badge;
#[path = "../socket.rs"]
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod looks;
pub(crate) mod notices;
pub(crate) mod power;
pub(crate) mod registration;
pub(crate) mod tray;

use std::path::Path;

/// Whether this runs in a Flatpak, which starts programs and opens links itself.
fn is_boxed() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists()
}
