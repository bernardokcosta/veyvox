//! How much of a window without a frame belongs to the app.
//!
//! What makes the window asks Windows whether it is maximized, and keeps it out of the taskbar
//! then. A window that is maximized stays so for Windows while it fills the screen.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{NCCALCSIZE_PARAMS, WM_NCCALCSIZE},
    },
};

/// Which of those who hear the messages of a window this is.
const LISTENER: usize = 1;

pub(crate) fn let_fill_screen(window: &impl HasWindowHandle) {
    let handle = window.window_handle().map(|it| it.as_raw());
    let Ok(RawWindowHandle::Win32(handle)) = handle else {
        return;
    };
    listen(HWND(handle.hwnd.get() as *mut _));
}

fn listen(window: HWND) {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: the function is there for as long as the program, and Windows forgets it with the
    // window.
    let is_heard = unsafe { SetWindowSubclass(window, Some(hear), LISTENER, 0) };
    if !is_heard.as_bool() {
        tracing::warn!("the window cannot fill the screen once it was maximized");
    }
}

#[expect(unsafe_code, reason = "Windows calls it")]
unsafe extern "system" fn hear(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
    _listener: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_NCCALCSIZE && wide.0 != 0 {
        // SAFETY: that is what this message has with it.
        let whole = unsafe { (*(long.0 as *const NCCALCSIZE_PARAMS)).rgrc[0] };
        if screen_of(&whole) == Some(whole) {
            // All of it belongs to the app, as it is.
            return LRESULT(0);
        }
    }
    // SAFETY: it is passed on as it came.
    unsafe { DefSubclassProc(window, message, wide, long) }
}

/// The screen that most of this is on.
fn screen_of(place: &RECT) -> Option<RECT> {
    let mut about = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
        ..Default::default()
    };
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: both places live until the calls return, and no screen only gives an error.
    let is_there = unsafe {
        let screen = MonitorFromRect(place, MONITOR_DEFAULTTONULL);
        GetMonitorInfoW(screen, &raw mut about)
    };
    is_there.as_bool().then_some(about.rcMonitor)
}

#[cfg(test)]
mod tests {
    use std::thread;

    use windows::{
        Win32::{
            System::StationsAndDesktops::{
                CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop,
            },
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IsZoomed,
                RegisterClassW, SW_MAXIMIZE, SWP_FRAMECHANGED, SWP_NOZORDER, SetWindowPos,
                ShowWindow, WINDOW_EX_STYLE, WNDCLASSW, WS_MAXIMIZEBOX, WS_POPUP, WS_THICKFRAME,
            },
        },
        core::w,
    };

    use super::*;

    /// How high the taskbar of this test is.
    const TASKBAR: i32 = 48;
    const ALL_RIGHTS: u32 = 0x1000_0000;

    /// What makes the windows of the app, which leaves the taskbar free as long as a window is
    /// maximized.
    #[expect(unsafe_code, reason = "Windows calls it")]
    unsafe extern "system" fn window_without_frame(
        window: HWND,
        message: u32,
        wide: WPARAM,
        long: LPARAM,
    ) -> LRESULT {
        // SAFETY: as in `hear`.
        unsafe {
            if message == WM_NCCALCSIZE && wide.0 != 0 {
                let about = &mut *(long.0 as *mut NCCALCSIZE_PARAMS);
                if IsZoomed(window).as_bool()
                    && let Some(screen) = screen_of(&about.rgrc[0])
                {
                    about.rgrc[0] = screen;
                    about.rgrc[0].bottom -= TASKBAR;
                }
                return LRESULT(0);
            }
            DefWindowProcW(window, message, wide, long)
        }
    }

    /// How high the part of the app is while the window is maximized, and while it fills the
    /// screen after that, and how high the screen is. Nobody sees it: it has a desktop of its
    /// own.
    fn heights(is_helped: bool) -> [i32; 3] {
        #[expect(unsafe_code, reason = "calls to Windows")]
        // SAFETY: the thread has no windows before it changes its desktop, and everything given
        // to a call lives until it returns.
        let test = move || unsafe {
            let desktop = CreateDesktopW(
                w!("veyvox-test-frame"),
                None,
                None,
                DESKTOP_CONTROL_FLAGS(0),
                ALL_RIGHTS,
                None,
            );
            SetThreadDesktop(desktop.unwrap()).unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_without_frame),
                lpszClassName: w!("veyvox-test-frame"),
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class.lpszClassName,
                None,
                WS_POPUP | WS_THICKFRAME | WS_MAXIMIZEBOX,
                10,
                10,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            if is_helped {
                listen(window);
            }
            let height = || {
                let mut inside = RECT::default();
                GetClientRect(window, &raw mut inside).unwrap();
                inside.bottom
            };

            let _ = ShowWindow(window, SW_MAXIMIZE);
            let maximized = height();
            let screen = screen_of(&RECT {
                left: 10,
                top: 10,
                right: 310,
                bottom: 210,
            })
            .unwrap();
            SetWindowPos(
                window,
                None,
                screen.left,
                screen.top,
                screen.right - screen.left,
                screen.bottom - screen.top,
                SWP_NOZORDER | SWP_FRAMECHANGED,
            )
            .unwrap();
            let full = height();
            DestroyWindow(window).unwrap();
            [maximized, full, screen.bottom - screen.top]
        };
        thread::spawn(test).join().unwrap()
    }

    #[test]
    fn a_maximized_window_fills_the_screen_when_it_is_asked_to() {
        let [maximized, full, screen] = heights(true);

        assert_eq!(maximized, screen - TASKBAR);
        assert_eq!(full, screen);
    }

    /// Once this fails, nothing here is needed any more.
    #[test]
    fn without_help_it_does_not() {
        let [_, full, screen] = heights(false);

        assert_eq!(full, screen - TASKBAR);
    }
}
