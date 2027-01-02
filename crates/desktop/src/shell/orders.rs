//! What the thread of the window is asked to do, from any other.

use std::sync::mpsc;

use dioxus_native::winit::event_loop::EventLoopProxy;

/// Something that only the thread of the window can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// Brings the window to the front, wherever it was.
    Show,
    /// Takes the window away. Everything else goes on.
    Hide,
    /// One or the other.
    ShowOrHide,
    /// Ends the app.
    Quit,
    /// Draws nothing while every screen is off, and everything once one is on.
    Screens {
        /// Whether all of them are off.
        are_dark: bool,
    },
    /// Writes down where the window is.
    KeepPlace,
    /// Looks for a new version.
    CheckForUpdate,
    /// Installs the one that is ready.
    InstallUpdate,
    /// The menus say something else now.
    UpdateMenus,
    /// Something from the menu `Edit` of macOS.
    #[cfg(target_os = "macos")]
    Edit(super::edit::Edit),
}

/// Gives orders to the thread of the window.
#[derive(Clone)]
pub(crate) struct Orders {
    given: mpsc::Sender<Order>,
    window: EventLoopProxy,
}

impl Orders {
    pub(crate) fn new(window: EventLoopProxy) -> (Self, mpsc::Receiver<Order>) {
        let (given, orders) = mpsc::channel();
        (Self { given, window }, orders)
    }

    /// Comes back at once. After the end of the window nothing happens any more.
    pub(crate) fn give(&self, order: Order) {
        if self.given.send(order).is_ok() {
            self.window.wake_up();
        }
    }
}
