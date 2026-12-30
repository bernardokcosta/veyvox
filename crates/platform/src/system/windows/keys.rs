//! Keys of Windows, through its raw input.
//!
//! A hook would be asked about every key before the program in front gets it, and Windows
//! drops one that is slow once. Raw input only tells, and moves of the mouse are told only
//! while a button of it was chosen.

use std::{
    collections::BTreeMap,
    mem::size_of,
    sync::mpsc,
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT,
                KeyboardAndMouse::{GetAsyncKeyState, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2},
                RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
                RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE,
                KillTimer, MSG, PostThreadMessageW, RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1,
                RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP, RI_MOUSE_BUTTON_5_DOWN,
                RI_MOUSE_BUTTON_5_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP,
                SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_QUIT, WM_TIMER,
            },
        },
    },
    core::{Result, w},
};

use crate::keys::{Input, KeysError, Sink, meant};

/// Windows does not tell that a key went up while it asks for a password or shows the lock
/// screen. So whether what is down still is gets checked, as rarely as nobody minds.
const CHECK_MS: u32 = 250;
const CHECK: usize = 1;
/// Generic desktop controls.
const PAGE: u16 = 1;
const MOUSE: u16 = 2;
const KEYBOARD: u16 = 6;

/// Anybody may listen.
pub(crate) const fn is_allowed(_asks: bool) -> bool {
    true
}

/// A thread that is told about keys until this is dropped.
pub(crate) struct Listener {
    thread: Option<JoinHandle<()>>,
    id: u32,
    has_mouse: bool,
}

impl Listener {
    pub(crate) fn start(sink: Sink, has_mouse: bool) -> std::result::Result<Self, KeysError> {
        let (tell, told) = mpsc::channel();
        let thread = thread::Builder::new().name("keys".to_owned());
        let thread = thread
            .spawn(move || match Window::new(has_mouse) {
                Ok(window) => {
                    #[expect(unsafe_code, reason = "a call to Windows")]
                    // SAFETY: It takes nothing.
                    let id = unsafe { GetCurrentThreadId() };
                    // Whoever started this waits for it.
                    if tell.send(Ok(id)).is_ok() {
                        window.listen(&sink);
                    }
                }
                Err(error) => {
                    let _ = tell.send(Err(error));
                }
            })
            .map_err(|error| KeysError::Failed(error.to_string()))?;
        let id = told
            .recv()
            .map_err(|error| KeysError::Failed(error.to_string()))?
            .map_err(|error| KeysError::Failed(error.to_string()))?;
        Ok(Self {
            thread: Some(thread),
            id,
            has_mouse,
        })
    }

    pub(crate) const fn has_mouse(&self) -> bool {
        self.has_mouse
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The thread runs until it gets this message, so the number is its own.
        let result = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        match (result, self.thread.take()) {
            (Ok(()), Some(thread)) => drop(thread.join()),
            (Err(error), _) => tracing::error!(%error, "keys are listened to until the end"),
            _ => {}
        }
    }
}

/// The window without a picture that Windows sends the keys to.
struct Window {
    handle: HWND,
    has_mouse: bool,
}

impl Window {
    fn new(has_mouse: bool) -> Result<Self> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The names live forever, and a window for messages needs nothing else.
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Veyvox keys"),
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
        }?;
        let window = Self { handle, has_mouse };
        window.register(true)?;
        Ok(window)
    }

    /// Begins or ends that Windows tells about keys.
    fn register(&self, is_on: bool) -> Result<()> {
        let device = |usage| RAWINPUTDEVICE {
            usUsagePage: PAGE,
            usUsage: usage,
            dwFlags: if is_on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if is_on { self.handle } else { HWND::default() },
        };
        let devices = [device(KEYBOARD), device(MOUSE)];
        let devices = if self.has_mouse {
            &devices[..]
        } else {
            &devices[..1]
        };
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The devices are read only now, and their size is right.
        unsafe {
            RegisterRawInputDevices(devices, size_u32::<RAWINPUTDEVICE>())
        }
    }

    /// Tells about keys until the thread is asked to end.
    fn listen(&self, sink: &Sink) {
        let mut held = Held::default();
        let mut message = MSG::default();
        loop {
            #[expect(unsafe_code, reason = "a call to Windows")]
            // SAFETY: The message is written into `message`, which is large enough.
            let answer = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
            if answer.0 <= 0 {
                break;
            }

            match message.message {
                WM_INPUT => {
                    if let Some(event) = read(message.lParam).as_ref().and_then(event) {
                        self.tell(&mut held, event, sink);
                    }
                }
                WM_TIMER => {
                    for event in held.gone(is_down) {
                        self.tell(&mut held, event, sink);
                    }
                }
                _ => {}
            }
            #[expect(unsafe_code, reason = "a call to Windows")]
            // SAFETY: It is a message that Windows just gave. It frees what belongs to it.
            unsafe {
                DispatchMessageW(&raw const message);
            }
        }
    }

    fn tell(&self, held: &mut Held, event: Event, sink: &Sink) {
        let was_empty = held.0.is_empty();
        held.note(event);
        match (was_empty, held.0.is_empty()) {
            (true, false) => self.check(true),
            (false, true) => self.check(false),
            _ => {}
        }
        sink(event.input);
    }

    /// Begins or ends to check what is held.
    fn check(&self, is_on: bool) {
        #[expect(unsafe_code, reason = "two calls to Windows")]
        // SAFETY: The window is there until the thread ends, and belongs to it.
        unsafe {
            if is_on {
                SetTimer(Some(self.handle), CHECK, CHECK_MS, None);
            } else if let Err(error) = KillTimer(Some(self.handle), CHECK) {
                tracing::debug!(%error, "a timer was gone already");
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let removed = self.register(false);
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The window was made by this thread and is destroyed only here.
        let destroyed = unsafe { DestroyWindow(self.handle) };
        if let Err(error) = removed.and(destroyed) {
            tracing::warn!(%error, "the window for keys did not end well");
        }
    }
}

/// Something that went down or up, and what Windows calls it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Event {
    input: Input,
    /// The virtual key, to ask whether it is still down.
    key: u16,
}

/// What is down.
#[derive(Debug, Default)]
struct Held(BTreeMap<u16, Input>);

impl Held {
    fn note(&mut self, event: Event) {
        match event.input {
            Input::Key { is_down: true, .. } | Input::Button { is_down: true, .. } => {
                self.0.insert(event.key, event.input);
            }
            _ => {
                let up = opposite(event.input);
                self.0.retain(|_, held| *held != up);
            }
        }
    }

    /// What went up without a word.
    fn gone(&self, is_down: impl Fn(u16) -> bool) -> Vec<Event> {
        let gone = self.0.iter().filter(|(key, _)| !is_down(**key));
        gone.map(|(key, input)| Event {
            input: opposite(*input),
            key: *key,
        })
        .collect()
    }
}

const fn opposite(input: Input) -> Input {
    match input {
        Input::Key { code, is_down } => Input::Key {
            code,
            is_down: !is_down,
        },
        Input::Button { button, is_down } => Input::Button {
            button,
            is_down: !is_down,
        },
        Input::Lost => Input::Lost,
    }
}

fn is_down(key: u16) -> bool {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: It takes any number.
    let state = unsafe { GetAsyncKeyState(i32::from(key)) };
    state < 0
}

/// What a message is about.
fn read(message: LPARAM) -> Option<RAWINPUT> {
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

fn event(input: &RAWINPUT) -> Option<Event> {
    if input.header.dwType == RIM_TYPEKEYBOARD.0 {
        #[expect(unsafe_code, reason = "a field of a C union")]
        // SAFETY: The header says that it is about a keyboard.
        let keyboard = unsafe { input.data.keyboard };
        let input = key(keyboard.MakeCode, u32::from(keyboard.Flags))?;
        return Some(Event {
            input,
            key: keyboard.VKey,
        });
    }
    if input.header.dwType == RIM_TYPEMOUSE.0 {
        #[expect(unsafe_code, reason = "a field of a C union")]
        // SAFETY: The header says that it is about a mouse, and every number is a flag.
        let flags = unsafe { input.data.mouse.Anonymous.Anonymous.usButtonFlags };
        return button(u32::from(flags));
    }
    None
}

/// The key with this scan code.
fn key(scan: u16, flags: u32) -> Option<Input> {
    // The first part of the code of Pause. The second one tells all there is to know.
    let is_pause = flags & RI_KEY_E1 != 0 && scan == 0x1D;
    // Num Lock and Pause have the same code, and only one of them is an extended key.
    let scan = match (flags & RI_KEY_E1 != 0, flags & RI_KEY_E0 != 0, scan) {
        (true, _, _) if is_pause => 0x45,
        (_, true, scan) => scan | 0xE000,
        (_, false, 0x45) => 0xE045,
        (_, false, scan) => scan,
    };
    let place = meant(|place| place.windows == scan)?;
    Some(Input::Key {
        code: place.code,
        is_down: flags & RI_KEY_BREAK == 0,
    })
}

/// What a button of the mouse did, if that is all the message says.
fn button(flags: u32) -> Option<Event> {
    let (button, is_down, key) = match flags {
        RI_MOUSE_MIDDLE_BUTTON_DOWN => (3, true, VK_MBUTTON),
        RI_MOUSE_MIDDLE_BUTTON_UP => (3, false, VK_MBUTTON),
        RI_MOUSE_BUTTON_4_DOWN => (4, true, VK_XBUTTON1),
        RI_MOUSE_BUTTON_4_UP => (4, false, VK_XBUTTON1),
        RI_MOUSE_BUTTON_5_DOWN => (5, true, VK_XBUTTON2),
        RI_MOUSE_BUTTON_5_UP => (5, false, VK_XBUTTON2),
        _ => return None,
    };
    Some(Event {
        input: Input::Button { button, is_down },
        key: key.0,
    })
}

#[expect(clippy::cast_possible_truncation, reason = "none of them is large")]
const fn size_u32<T>() -> u32 {
    size_of::<T>() as u32
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::letter(0x32, 0, "KeyM", true)]
    #[case::let_go(0x32, 1, "KeyM", false)]
    #[case::right_control(0x1D, 2, "ControlRight", true)]
    #[case::left_control(0x1D, 0, "ControlLeft", true)]
    #[case::arrow(0x48, 3, "ArrowUp", false)]
    #[case::number_pad(0x48, 0, "Numpad8", true)]
    #[case::number_lock(0x45, 0, "NumLock", true)]
    #[case::pause(0x1D, 4, "Pause", true)]
    fn a_scan_code_means_a_key(
        #[case] scan: u16,
        #[case] flags: u32,
        #[case] code: &'static str,
        #[case] is_down: bool,
    ) {
        assert_eq!(key(scan, flags), Some(Input::Key { code, is_down }));
    }

    #[test]
    fn a_code_that_nobody_can_choose_means_nothing() {
        assert_eq!(key(0x7F, 0), None);
        // What Windows adds before some keys to undo Shift.
        assert_eq!(key(0x2A, 2), None);
    }

    #[rstest]
    #[case(RI_MOUSE_MIDDLE_BUTTON_DOWN, Some((3, true)))]
    #[case(RI_MOUSE_BUTTON_5_UP, Some((5, false)))]
    #[case::left(1, None)]
    #[case::a_move(0, None)]
    fn a_flag_means_a_button(#[case] flags: u32, #[case] expected: Option<(u8, bool)>) {
        let input = expected.map(|(button, is_down)| Input::Button { button, is_down });

        assert_eq!(button(flags).map(|event| event.input), input);
    }

    #[test]
    fn a_key_that_went_up_without_a_word_is_let_go() {
        let mut held = Held::default();
        let down = |code, key| Event {
            input: Input::Key {
                code,
                is_down: true,
            },
            key,
        };
        held.note(down("KeyA", 65));
        held.note(down("KeyB", 66));

        let gone = held.gone(|key| key == 66);

        let up = Input::Key {
            code: "KeyA",
            is_down: false,
        };
        assert_eq!(gone.iter().map(|it| it.input).collect::<Vec<_>>(), [up]);
        held.note(gone[0]);
        assert_eq!(held.0.len(), 1);
    }

    /// Only that Windows accepts it: what is pressed meanwhile is not looked at.
    #[test]
    #[ignore = "Windows tells this test about keys for a moment"]
    fn windows_lets_it_listen() {
        let listener = Listener::start(Arc::new(|_| {}), true).unwrap();

        assert!(listener.has_mouse());
    }
}
