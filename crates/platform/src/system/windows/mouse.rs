//! Steps of the mouse on Windows, through its raw input.

use std::{
    sync::mpsc,
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::{
            GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
        },
        UI::{
            Input::{MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, RAWMOUSE, RIM_TYPEMOUSE},
            WindowsAndMessaging::{
                DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, MSG, PM_REMOVE,
                PeekMessageW, PostThreadMessageW, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
                SM_CYVIRTUALSCREEN, WM_INPUT, WM_QUIT,
            },
        },
    },
    core::{Result, w},
};

use super::raw;
use crate::mouse::{MouseError, Sink};

/// A mouse can say something 8000 times a second. Nobody sees more than this.
const PAUSE: Duration = Duration::from_micros(500);
/// How far something without steps, such as a mouse from far away, is from one side of the
/// screen to the other.
const ACROSS: f64 = 65_535.0;

/// A thread that is told about the mouse until this is dropped.
pub(crate) struct Reader {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Reader {
    pub(crate) fn start(tell: Sink) -> std::result::Result<Self, MouseError> {
        let failed = |error: &dyn std::fmt::Display| MouseError::Failed(error.to_string());
        let (say, said) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("mouse".to_owned())
            .spawn(move || match Window::new() {
                Ok(window) => {
                    #[expect(unsafe_code, reason = "calls to Windows")]
                    // SAFETY: They take only the thread itself.
                    let id = unsafe {
                        // It does next to nothing, but at once.
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                        GetCurrentThreadId()
                    };
                    // Whoever started this waits for it.
                    if say.send(Ok(id)).is_ok() {
                        window.listen(&tell);
                    }
                }
                Err(error) => {
                    let _ = say.send(Err(error));
                }
            })
            .map_err(|error| failed(&error))?;
        let id = said
            .recv()
            .map_err(|error| failed(&error))?
            .map_err(|error| failed(&error))?;
        Ok(Self {
            thread: Some(thread),
            id,
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The thread runs until it gets this message, so the number is its own.
        let result = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        match (result, self.thread.take()) {
            (Ok(()), Some(thread)) => drop(thread.join()),
            (Err(error), _) => tracing::error!(%error, "the mouse is followed until the end"),
            _ => {}
        }
    }
}

struct Window(HWND);

impl Window {
    fn new() -> Result<Self> {
        let window = Self(raw::window(w!("Veyvox mouse"))?);
        raw::set_motion(Some(window.0))?;
        Ok(window)
    }

    fn listen(&self, tell: &Sink) {
        let mut track = Track::default();
        let mut message = MSG::default();
        loop {
            #[expect(unsafe_code, reason = "a call to Windows")]
            // SAFETY: The message is written into `message`, which is large enough.
            let answer = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
            if answer.0 <= 0 {
                break;
            }
            let mut by = track.hear(&message);
            while let Some(message) = self.next_step() {
                let more = track.hear(&message);
                by = (by.0 + more.0, by.1 + more.1);
            }
            if by != (0.0, 0.0) {
                tell(by.0, by.1);
                thread::sleep(PAUSE);
            }
        }
    }

    /// What else the mouse did by now.
    fn next_step(&self) -> Option<MSG> {
        let mut message = MSG::default();
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The message is written into `message`, and the window belongs to this thread.
        let is_there = unsafe {
            PeekMessageW(
                &raw mut message,
                Some(self.0),
                WM_INPUT,
                WM_INPUT,
                PM_REMOVE,
            )
        };
        is_there.as_bool().then_some(message)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let removed = raw::set_motion(None);
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The window was made by this thread and is destroyed only here.
        let destroyed = unsafe { DestroyWindow(self.0) };
        if let Err(error) = removed.and(destroyed) {
            tracing::warn!(%error, "the window for the mouse did not end well");
        }
    }
}

/// Where something without steps was last, in parts of [`ACROSS`].
#[derive(Debug, Default)]
struct Track {
    last: Option<(i32, i32)>,
}

impl Track {
    /// How far the mouse went with this message.
    fn hear(&mut self, message: &MSG) -> (f64, f64) {
        let input = (message.message == WM_INPUT)
            .then(|| raw::read(message.lParam))
            .flatten();
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It is a message that Windows just gave. It frees what belongs to it.
        unsafe {
            DispatchMessageW(message);
        }
        let Some(input) = input.filter(|input| input.header.dwType == RIM_TYPEMOUSE.0) else {
            return (0.0, 0.0);
        };
        #[expect(unsafe_code, reason = "fields of C unions")]
        // SAFETY: The header says that it is about a mouse, and every number is a flag.
        let (mouse, buttons) = unsafe {
            let mouse = input.data.mouse;
            (mouse, mouse.Anonymous.Anonymous.usButtonFlags)
        };
        if buttons != 0 {
            raw::hand_on(buttons);
        }
        self.step(&mouse, screen)
    }

    fn step(&mut self, mouse: &RAWMOUSE, screen: impl Fn(bool) -> (f64, f64)) -> (f64, f64) {
        let to = (mouse.lLastX, mouse.lLastY);
        if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
            self.last = None;
            return (to.0.into(), to.1.into());
        }
        let (width, height) = screen(mouse.usFlags.0 & MOUSE_VIRTUAL_DESKTOP.0 != 0);
        let (x, y) = self.last.replace(to).unwrap_or(to);
        let by = |to: i32, from: i32, side: f64| f64::from(to - from) * side / ACROSS;
        (by(to.0, x, width), by(to.1, y, height))
    }
}

/// How large the first screen is, or all of them together.
fn screen(has_all: bool) -> (f64, f64) {
    let (width, height) = if has_all {
        (SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
    } else {
        (SM_CXSCREEN, SM_CYSCREEN)
    };
    #[expect(unsafe_code, reason = "two calls to Windows")]
    // SAFETY: It takes only numbers.
    let (width, height) = unsafe { (GetSystemMetrics(width), GetSystemMetrics(height)) };
    (width.into(), height.into())
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::MOUSE_MOVE_RELATIVE;

    use super::*;

    fn mouse(flags: windows::Win32::UI::Input::MOUSE_STATE, x: i32, y: i32) -> RAWMOUSE {
        RAWMOUSE {
            usFlags: flags,
            lLastX: x,
            lLastY: y,
            ..RAWMOUSE::default()
        }
    }

    fn small(_has_all: bool) -> (f64, f64) {
        (1000.0, 500.0)
    }

    #[test]
    fn a_mouse_says_its_steps() {
        let mut track = Track::default();

        let step = track.step(&mouse(MOUSE_MOVE_RELATIVE, 3, -2), small);

        assert_eq!(step, (3.0, -2.0));
    }

    #[test]
    fn what_has_only_places_went_from_the_last_one_to_the_next() {
        let mut track = Track::default();
        let at = |x, y| mouse(MOUSE_MOVE_ABSOLUTE, x, y);

        // Nobody knows where it was before.
        assert_eq!(track.step(&at(100, 100), small), (0.0, 0.0));

        assert_eq!(
            track.step(&at(100 + 65_535, 100 + 65_535), small),
            (1000.0, 500.0)
        );
    }

    /// Only that Windows accepts it, and that it ends: the mouse is not touched.
    #[test]
    #[ignore = "Windows tells this test about the mouse for a moment"]
    fn windows_lets_it_follow() {
        drop(Reader::start(Box::new(|_, _| {})).unwrap());
    }
}
