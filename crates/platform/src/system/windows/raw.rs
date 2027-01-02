//! What keys and the mouse have in common: windows without a picture, which Windows tells
//! about devices.
//!
//! It tells only one window of a program about a kind of device, so the one for keys and the
//! one for the mouse would take the mouse from each other. The latter has it while it is
//! there, and hands on what buttons do ([`BUTTONS`]).

use std::mem::size_of;

use parking_lot::Mutex;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
                RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, HWND_MESSAGE, PostMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
            },
        },
    },
    core::{PCWSTR, Result, w},
};

/// Generic desktop controls.
const PAGE: u16 = 1;
const MOUSE: u16 = 2;
const KEYBOARD: u16 = 6;
/// Buttons of the mouse did something, as Windows has it in `usButtonFlags`.
pub(super) const BUTTONS: u32 = WM_APP + 1;

/// Who wants to hear of the mouse, by the number of the window.
static MOUSE_GOES_TO: Mutex<Wanted> = Mutex::new(Wanted {
    keys: None,
    motion: None,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wanted {
    keys: Option<isize>,
    motion: Option<isize>,
}

impl Wanted {
    const fn first(self) -> Option<isize> {
        match self.motion {
            Some(window) => Some(window),
            None => self.keys,
        }
    }

    /// Changes who wants it, and has Windows tell whoever comes first now.
    fn change(&mut self, change: impl FnOnce(&mut Self)) -> Result<()> {
        let before = *self;
        change(self);
        if self.first() == before.first() {
            return Ok(());
        }
        register(MOUSE, self.first().map(handle)).inspect_err(|_| *self = before)
    }
}

const fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn number(window: HWND) -> isize {
    window.0 as isize
}

/// Has the window for keys hear of the mouse as well, or not any more.
pub(super) fn set_keys(window: Option<HWND>) -> Result<()> {
    let window = window.map(number);
    MOUSE_GOES_TO.lock().change(|it| it.keys = window)
}

/// Has this window hear of the mouse before all others, or no window of this kind any more.
pub(super) fn set_motion(window: Option<HWND>) -> Result<()> {
    let window = window.map(number);
    MOUSE_GOES_TO.lock().change(|it| it.motion = window)
}

/// Tells the window for keys about buttons of the mouse.
pub(super) fn hand_on(buttons: u16) {
    let Some(window) = MOUSE_GOES_TO.lock().keys else {
        return;
    };
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: There are only numbers in it. A window that is gone gets nothing.
    let result = unsafe {
        let buttons = WPARAM(usize::from(buttons));
        PostMessageW(Some(handle(window)), BUTTONS, buttons, LPARAM(0))
    };
    if let Err(error) = result {
        tracing::warn!(%error, "a button of the mouse is not heard");
    }
}

/// Has Windows tell a window about the keyboard, or nobody any more.
pub(super) fn set_keyboard(window: Option<HWND>) -> Result<()> {
    register(KEYBOARD, window)
}

fn register(usage: u16, window: Option<HWND>) -> Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: PAGE,
        usUsage: usage,
        dwFlags: if window.is_some() {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: window.unwrap_or_default(),
    };
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: The device is read only now, and its size is right.
    unsafe {
        RegisterRawInputDevices(&[device], size_u32::<RAWINPUTDEVICE>())
    }
}

/// A window that only gets messages, on this thread.
pub(super) fn window(name: PCWSTR) -> Result<HWND> {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: The names live until it returns, and a window for messages needs nothing else.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            name,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
}

/// What a message is about.
pub(super) fn read(message: LPARAM) -> Option<RAWINPUT> {
    let mut input = RAWINPUT::default();
    let mut size = size_u32::<RAWINPUT>();
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: Keyboards and mice, the only devices that were asked for, write no more than
    // a `RAWINPUT`, and `size` says how much there is.
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(message.0 as *mut _),
            RID_INPUT,
            Some((&raw mut input).cast()),
            &raw mut size,
            size_u32::<RAWINPUTHEADER>(),
        )
    };
    (read != u32::MAX && read != 0).then_some(input)
}

#[expect(clippy::cast_possible_truncation, reason = "none of them is large")]
const fn size_u32<T>() -> u32 {
    size_of::<T>() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_follows_the_mouse_comes_before_keys() {
        let keys = Wanted {
            keys: Some(1),
            motion: None,
        };
        let both = Wanted {
            motion: Some(2),
            ..keys
        };

        assert_eq!(keys.first(), Some(1));
        assert_eq!(both.first(), Some(2));
        assert_eq!(Wanted { keys: None, ..keys }.first(), None);
    }

    #[test]
    fn keys_that_begin_meanwhile_do_not_take_the_mouse() {
        let mut wanted = Wanted {
            keys: None,
            motion: Some(2),
        };

        // Windows is not asked, or it would refuse: there is no such window.
        wanted.change(|it| it.keys = Some(1)).unwrap();

        assert_eq!(wanted.first(), Some(2));
        assert_eq!(wanted.keys, Some(1));
    }
}
