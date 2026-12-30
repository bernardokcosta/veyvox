//! How apps shall look on Windows.

use std::{ffi::c_void, future::Ready, future::ready};

use windows::{
    Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    },
    core::BOOL,
};
use windows_registry::CURRENT_USER;

use crate::looks::Looks;

const COLORS: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub(crate) fn read() -> Ready<Looks> {
    ready(Looks {
        less_motion: !is_animated(),
        less_glass: CURRENT_USER
            .open(COLORS)
            .and_then(|key| key.get_u32("EnableTransparency"))
            .is_ok_and(|is_on| is_on == 0),
    })
}

/// "Animation effects" in the settings.
fn is_animated() -> bool {
    let mut is_animated = BOOL::from(true);
    let answer: *mut c_void = (&raw mut is_animated).cast();
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: This question is answered with one `BOOL`, and that is where the pointer leads.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(answer),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_err() || is_animated.as_bool()
}
