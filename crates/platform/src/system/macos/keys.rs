//! Keys of macOS, through an event tap that only listens.
//!
//! The person using the computer has to allow it, under accessibility in the settings.

use std::{
    ffi::c_void,
    ptr::{NonNull, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMachPort, CFRetained, CFRunLoop, CFString, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};

use crate::keys::{Input, KeysError, Sink, meant};

/// Longer than anybody holds a key. What waits is woken up when it shall end.
const LONG: f64 = 1e9;
/// How much further the app counts the buttons of a mouse than macOS.
const BUTTONS: i64 = 1;

#[expect(unsafe_code, reason = "no crate has this part of macOS")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: Option<&CFDictionary>) -> u8;
}

pub(crate) fn is_allowed(asks: bool) -> bool {
    #[expect(unsafe_code, reason = "a name that macOS keeps")]
    // SAFETY: It is there from the start and never changes.
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    let options = CFDictionary::from_slices(&[prompt], &[CFBoolean::new(asks)]);
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: The dictionary has the name and the kind of value that the function reads.
    let is_trusted = unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
    is_trusted != 0
}

/// A thread that is told about keys until this is dropped.
pub(crate) struct Listener {
    thread: Option<JoinHandle<()>>,
    end: End,
}

/// What ends the thread from another one.
struct End {
    is_over: Arc<AtomicBool>,
    tap: CFRetained<CFMachPort>,
    turns: CFRetained<CFRunLoop>,
}

#[expect(
    unsafe_code,
    reason = "the types do not say what may be called from anywhere"
)]
// SAFETY: Both are counted by atomics. Only what macOS allows from other threads is called
// on them: to make the port invalid, and to stop the loop.
unsafe impl Send for End {}

/// What the tap gets to see.
struct Heard {
    sink: Sink,
    tap: std::cell::OnceCell<CFRetained<CFMachPort>>,
}

impl Listener {
    /// Buttons always come too: the tap wants no moves with them.
    pub(crate) fn start(sink: Sink, _has_mouse: bool) -> Result<Self, KeysError> {
        if !is_allowed(false) {
            return Err(KeysError::NotAllowed);
        }
        let (tell, told) = mpsc::sync_channel(1);
        let thread = thread::Builder::new().name("keys".to_owned());
        let thread = thread
            .spawn(move || listen(&sink, &tell))
            .map_err(|error| KeysError::Failed(error.to_string()))?;
        let end = told
            .recv()
            .map_err(|_| KeysError::Failed("macOS gives no tap".to_owned()))?;
        Ok(Self {
            thread: Some(thread),
            end,
        })
    }

    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) const fn has_mouse(&self) -> bool {
        true
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.end.is_over.store(true, Ordering::Relaxed);
        // Without its source the loop ends, also if it did not begin yet.
        self.end.tap.invalidate();
        self.end.turns.stop();
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

fn listen(sink: &Sink, tell: &mpsc::SyncSender<End>) {
    let heard = Box::new(Heard {
        sink: Arc::clone(sink),
        tap: std::cell::OnceCell::new(),
    });
    let about = std::ptr::from_ref(&*heard).cast_mut().cast::<c_void>();
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: `hear` has the signature of such a function. What it gets lives until the end
    // of this function, and the tap calls nothing after this thread left its loop.
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::TailAppendEventTap,
            CGEventTapOptions::ListenOnly,
            wanted(),
            Some(hear),
            about,
        )
    };
    let Some(tap) = tap else {
        return;
    };
    let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0);
    let (Some(source), Some(turns)) = (source, CFRunLoop::current()) else {
        return;
    };
    #[expect(unsafe_code, reason = "a name that macOS keeps")]
    // SAFETY: It is there from the start and never changes.
    let mode = unsafe { kCFRunLoopDefaultMode };
    turns.add_source(Some(&source), mode);
    let _ = heard.tap.set(tap.clone());
    let is_over = Arc::new(AtomicBool::new(false));
    let end = End {
        is_over: Arc::clone(&is_over),
        tap: tap.clone(),
        turns,
    };
    if tell.send(end).is_err() {
        return;
    }
    while !is_over.load(Ordering::Relaxed) && tap.is_valid() {
        CFRunLoop::run_in_mode(mode, LONG, false);
    }
    tap.invalidate();
    sink(Input::Lost);
}

fn wanted() -> CGEventMask {
    [
        CGEventType::KeyDown,
        CGEventType::KeyUp,
        CGEventType::FlagsChanged,
        CGEventType::OtherMouseDown,
        CGEventType::OtherMouseUp,
    ]
    .into_iter()
    .fold(0, |mask, it| mask | (1 << it.0))
}

#[expect(unsafe_code, reason = "macOS calls it")]
/// # Safety
///
/// `about` is the [`Heard`] that the tap was made with.
unsafe extern "C-unwind" fn hear(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    about: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: The caller promises it, and it is only read.
    let heard = unsafe { &*about.cast::<Heard>() };
    if kind == CGEventType::TapDisabledByTimeout || kind == CGEventType::TapDisabledByUserInput {
        // Something was missed meanwhile, perhaps that a key was let go.
        (heard.sink)(Input::Lost);
        if let Some(tap) = heard.tap.get() {
            CGEvent::tap_enable(tap, true);
        }
        return null_mut();
    }
    // SAFETY: The event is there during the call.
    let event = unsafe { event.as_ref() };
    let number = |field| CGEvent::integer_value_field(Some(event), field);
    let inputs = match kind {
        CGEventType::KeyDown => [key(number(CGEventField::KeyboardEventKeycode), true), None],
        CGEventType::KeyUp => [key(number(CGEventField::KeyboardEventKeycode), false), None],
        CGEventType::FlagsChanged => modifier(
            number(CGEventField::KeyboardEventKeycode),
            CGEvent::flags(Some(event)),
        ),
        CGEventType::OtherMouseDown => [
            button(number(CGEventField::MouseEventButtonNumber), true),
            None,
        ],
        CGEventType::OtherMouseUp => [
            button(number(CGEventField::MouseEventButtonNumber), false),
            None,
        ],
        _ => [None, None],
    };
    for input in inputs.into_iter().flatten() {
        (heard.sink)(input);
    }
    // A tap that only listens changes nothing, whatever it returns.
    null_mut()
}

fn key(number: i64, is_down: bool) -> Option<Input> {
    let number = u16::try_from(number).ok()?;
    let place = meant(|it| it.mac == Some(number))?;
    Some(Input::Key {
        code: place.code,
        is_down,
    })
}

fn button(number: i64, is_down: bool) -> Option<Input> {
    let button = u8::try_from(number + BUTTONS).ok()?;
    Some(Input::Button { button, is_down })
}

/// Of these keys macOS only says that something is held now, and which key changed. The
/// lowest bits know the left one from the right one; they are in `IOLLEvent.h`.
fn modifier(number: i64, flags: CGEventFlags) -> [Option<Input>; 2] {
    /// The lock says whether it is on, and not whether somebody holds it.
    const CAPS_LOCK: i64 = 57;
    if number == CAPS_LOCK {
        return [key(number, true), key(number, false)];
    }
    let bit = match number {
        59 => 0x1,
        56 => 0x2,
        60 => 0x4,
        55 => 0x8,
        54 => 0x10,
        58 => 0x20,
        61 => 0x40,
        62 => 0x2000,
        63 => CGEventFlags::MaskSecondaryFn.0,
        _ => return [None, None],
    };
    [key(number, flags.0 & bit != 0), None]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_left_and_the_right_key_are_told_apart() {
        let both = CGEventFlags(0x2 | 0x4 | CGEventFlags::MaskShift.0);
        let right = CGEventFlags(0x4 | CGEventFlags::MaskShift.0);

        assert_eq!(modifier(56, both)[0], key(56, true));
        assert_eq!(modifier(56, right)[0], key(56, false));
        assert_eq!(modifier(60, right)[0], key(60, true));
    }
}
