//! How apps shall look on macOS.

use std::future::{Ready, ready};

use objc2_app_kit::NSWorkspace;

use crate::looks::Looks;

pub(crate) fn read() -> Ready<Looks> {
    let system = NSWorkspace::sharedWorkspace();
    ready(Looks {
        less_motion: system.accessibilityDisplayShouldReduceMotion(),
        less_glass: system.accessibilityDisplayShouldReduceTransparency(),
    })
}
