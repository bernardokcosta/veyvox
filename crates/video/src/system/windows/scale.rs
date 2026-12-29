//! Windows gives a program that does not ask smaller screens than there are.

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

pub(crate) fn see_every_pixel() {
    // SAFETY: it changes a setting of this process and takes no memory.
    let done = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if let Err(error) = done {
        // Something else decided it before.
        tracing::debug!(%error, "the scale of screens stays");
    }
}
