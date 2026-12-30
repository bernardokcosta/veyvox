//! The size of the icon in the tray.

use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::pictures::{Picture, symbol};

/// As large as Windows shows it, so that it does not have to be made to fit.
pub(crate) fn tray_picture() -> Picture {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: It takes a number that Windows knows.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    symbol(u32::try_from(size).unwrap_or_default().max(16))
}
