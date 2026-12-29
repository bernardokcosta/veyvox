//! What a system knows about the app.

use std::path::Path;

use crate::identity::Identity;

/// Tells the system who this program is, before it opens a window.
pub fn introduce(identity: &Identity) {
    crate::system::registration::introduce(identity);
}

/// Tells the system that the app opens its links, and who sends its notices. `icon` is a
/// file with its picture. Reads and writes files, so not on the thread of a window.
pub fn register(identity: &Identity, icon: &Path) {
    crate::system::registration::register(identity, icon);
}
