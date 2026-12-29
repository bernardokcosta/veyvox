//! What happens to the window, on its way from the threads of Java to the one that draws.

use std::{collections::VecDeque, sync::mpsc::SyncSender, time::Instant};

use ndk::native_window::NativeWindow;
use parking_lot::{Condvar, Mutex};

use crate::spoken::Wish;

/// More than this do not wait: only fingers are that fast, and the oldest movement is the one
/// that nobody misses.
const WAITING: usize = 512;

/// What a finger, a pen or a mouse does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gesture {
    /// Down on a screen that nothing touched before.
    First,
    Down,
    /// One that is down already and was for a page of others so far.
    Again,
    Move,
    Up,
    /// The system took it for something of its own.
    Cancel,
}

/// One finger at a moment, or another pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Finger {
    pub(crate) gesture: Gesture,
    pub(crate) id: i32,
    pub(crate) is_mouse: bool,
    /// The second button of a mouse.
    pub(crate) is_second: bool,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) pressure: f32,
}

/// A key of a keyboard that is plugged in, or one that has no text on that of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) is_down: bool,
    pub(crate) code: i32,
    /// What it writes with the modifiers that are held.
    pub(crate) text: Option<char>,
    /// `KeyEvent.META_…`.
    pub(crate) modifiers: i32,
    pub(crate) is_repeated: bool,
}

/// What the keyboard of the screen made of the text of a field. Places are in UTF-16, as Java
/// counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    /// What the field had when the keyboard began with it, by [`Shared`](super::Shared).
    pub(crate) round: i32,
    pub(crate) text: String,
    pub(crate) selection: (usize, usize),
}

/// Something that happened.
#[derive(Debug)]
pub(crate) enum Event {
    /// There is something to draw on.
    Shown(NativeWindow, (u32, u32)),
    Resized(u32, u32),
    /// There will be nothing to draw on. Java waits for the answer, and takes it away then.
    Hidden(SyncSender<()>),
    Finger(Finger),
    /// The wheel of a mouse, in lines to the right and down.
    Wheel {
        x: f32,
        y: f32,
        across: f32,
        down: f32,
    },
    Key(Key),
    Edit(Edit),
    /// How many pixels at the bottom the keyboard covers.
    Covered(u32),
    /// Pixels of the screen for one of the page.
    Density(f64),
    Focus(bool),
    /// Whoever reads the page aloud wants something of it.
    Spoken(Wish),
}

/// Everything that waits.
#[derive(Debug, Default)]
struct Waiting {
    events: VecDeque<Event>,
    is_woken: bool,
    has_to_draw: bool,
}

/// What there is to do next.
#[derive(Debug, Default)]
pub(crate) struct Work {
    pub(crate) events: VecDeque<Event>,
    /// Somebody woke the loop.
    pub(crate) is_woken: bool,
}

/// The queue. One thread takes from it, and any gives to it.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    waiting: Mutex<Waiting>,
    has_more: Condvar,
}

impl Queue {
    pub(crate) fn push(&self, event: Event) {
        let mut waiting = self.waiting.lock();
        match (waiting.events.back_mut(), event) {
            // Only where it is now counts.
            (Some(Event::Finger(last)), Event::Finger(next))
                if last.gesture == Gesture::Move
                    && next.gesture == Gesture::Move
                    && last.id == next.id =>
            {
                *last = next;
            }
            (Some(Event::Resized(width, height)), Event::Resized(next_width, next_height)) => {
                (*width, *height) = (next_width, next_height);
            }
            (Some(Event::Covered(last)), Event::Covered(next)) => *last = next,
            (_, event) => {
                if waiting.events.len() >= WAITING {
                    let is_movement = |event: &Event| {
                        matches!(
                            event,
                            Event::Finger(Finger {
                                gesture: Gesture::Move,
                                ..
                            })
                        )
                    };
                    let oldest = waiting.events.iter().position(is_movement);
                    if let Some(oldest) = oldest {
                        waiting.events.remove(oldest);
                    }
                }
                waiting.events.push_back(event);
            }
        }
        self.has_more.notify_one();
    }

    pub(crate) fn wake(&self) {
        self.waiting.lock().is_woken = true;
        self.has_more.notify_one();
    }

    pub(crate) fn draw(&self) {
        self.waiting.lock().has_to_draw = true;
        self.has_more.notify_one();
    }

    /// Waits for something to do, but not longer than until then. A picture that is wanted is
    /// something to do only if it `can_draw`.
    pub(crate) fn next(&self, until: Option<Instant>, can_draw: bool) -> Work {
        let mut waiting = self.waiting.lock();
        while waiting.events.is_empty() && !waiting.is_woken && !(waiting.has_to_draw && can_draw) {
            match until {
                Some(until) => {
                    if self.has_more.wait_until(&mut waiting, until).timed_out() {
                        break;
                    }
                }
                None => self.has_more.wait(&mut waiting),
            }
        }
        Work {
            events: std::mem::take(&mut waiting.events),
            is_woken: std::mem::take(&mut waiting.is_woken),
        }
    }

    /// Whether a picture was wanted since this was asked. After everything else, so that what
    /// just happened is in it too.
    pub(crate) fn takes_draw(&self) -> bool {
        std::mem::take(&mut self.waiting.lock().has_to_draw)
    }
}
