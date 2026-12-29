//! What the desktop knows about the app.

use std::{path::Path, process::Command};

use super::is_boxed;
use crate::identity::{Identity, SCHEMES};

/// A window says itself which app it is of.
pub(crate) const fn introduce(_identity: &Identity) {}

/// Makes the app the one that opens its links. What it looks like and which links it knows
/// is in the file that was installed with it.
pub(crate) fn register(identity: &Identity, _icon: &Path) {
    if !identity.is_real || is_boxed() {
        return;
    }
    for scheme in SCHEMES {
        let file = format!("{}.desktop", identity.id);
        let set = ["set", "default-url-scheme-handler", scheme, &file];
        match Command::new("xdg-settings").args(set).output() {
            Ok(output) if output.status.success() => {}
            // Such as an AppImage that nobody installed.
            Ok(output) => {
                tracing::info!(status = %output.status, scheme, "links stay as they were");
            }
            Err(error) => {
                tracing::info!(%error, "links stay as they were");
                return;
            }
        }
    }
}
