//! A window without a frame of the system that fills the screen.
//!
//! Only Windows needs help with it. There, a window that was maximized before would leave the
//! place of the taskbar empty, and nobody would hear that it is larger.

use raw_window_handle::HasWindowHandle;

/// Lets a window be as large as its screen. Once for every window without a frame, on the
/// thread it belongs to.
pub fn let_fill_screen(window: &impl HasWindowHandle) {
    #[cfg(windows)]
    crate::system::frame::let_fill_screen(window);
    #[cfg(not(windows))]
    let _ = window;
}
