//! The number on the icon in the Dock.

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSString;
use raw_window_handle::HasWindowHandle;

use crate::identity::Identity;

pub(crate) struct Shown;

impl Shown {
    pub(crate) const fn new(_identity: &Identity) -> Self {
        Self
    }

    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) fn show(&self, _window: &impl HasWindowHandle, count: u32, _description: &str) {
        let Some(thread) = MainThreadMarker::new() else {
            return;
        };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        let app = NSApplication::sharedApplication(thread);
        app.dockTile().setBadgeLabel(label.as_deref());
    }
}
