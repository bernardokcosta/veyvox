//! What macOS knows about the app.

use std::path::Path;

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString};

use super::is_bundled;
use crate::identity::{Identity, SCHEMES};

/// The bundle says who the app is.
pub(crate) const fn introduce(_identity: &Identity) {}

/// Makes the app the one that opens its links. Which ones it can open is in its bundle.
pub(crate) fn register(identity: &Identity, _icon: &Path) {
    if !identity.is_real || !is_bundled() {
        return;
    }
    let place = NSBundle::mainBundle().bundleURL();
    for scheme in SCHEMES {
        let scheme = NSString::from_str(scheme);
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &place, &scheme, None,
            );
    }
}
