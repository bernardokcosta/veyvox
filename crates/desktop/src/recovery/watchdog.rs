//! Notices a window that does not answer any more. Nobody could close it, and nothing in it
//! could offer help.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

/// How often the thread of the window gives a sign of life, and how often somebody looks.
pub(crate) const BEAT: Duration = Duration::from_secs(5);
/// So many times it may stay silent, which is about 40 seconds. Times are counted, because a
/// computer that sleeps asks nobody.
const MOST: u32 = 8;

/// What the thread of the window does, for whoever looks from outside.
#[derive(Clone, Default)]
pub(crate) struct Pulse(Arc<Signs>);

#[derive(Default)]
struct Signs {
    /// How often somebody looked since the thread last answered.
    looks: AtomicU32,
    /// A driver can keep it waiting for as long as no screen shows anything.
    is_dark: AtomicBool,
    is_drawing: AtomicBool,
}

impl Pulse {
    /// The thread of the window is alive.
    pub(crate) fn answer(&self) {
        self.0.looks.store(0, Ordering::Relaxed);
    }

    /// Whether every screen is off. Nobody misses the window then, and nobody counts.
    pub(crate) fn set_dark(&self, is_dark: bool) {
        self.0.is_dark.store(is_dark, Ordering::Relaxed);
        self.answer();
    }

    /// Whether the thread is about to draw, or did.
    pub(crate) fn set_drawing(&self, is_drawing: bool) {
        self.0.is_drawing.store(is_drawing, Ordering::Relaxed);
    }

    pub(super) fn is_drawing(&self) -> bool {
        self.0.is_drawing.load(Ordering::Relaxed)
    }

    /// Says whether nobody has answered for too long.
    fn is_silent(&self) -> bool {
        !self.0.is_dark.load(Ordering::Relaxed)
            && self.0.looks.fetch_add(1, Ordering::Relaxed) >= MOST
    }
}

/// Looks every `pause`, for as long as the app runs, and calls `give_up` once if there was no
/// [`Pulse::answer`] for too long.
pub(crate) fn watch(
    pulse: Pulse,
    pause: Duration,
    give_up: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("watchdog".to_owned())
        .spawn(move || {
            loop {
                thread::sleep(pause);
                if pulse.is_silent() {
                    give_up();
                    return;
                }
            }
        })
        .map(drop)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const PAUSE: Duration = Duration::from_millis(1);
    const PATIENCE: Duration = Duration::from_secs(20);

    #[test]
    fn a_window_that_answers_is_left_alone() {
        let pulse = Pulse::default();
        for _ in 0..3 {
            for _ in 0..MOST {
                assert!(!pulse.is_silent());
            }
            pulse.answer();
        }
    }

    #[test]
    fn a_window_that_nobody_can_see_may_be_silent() {
        let pulse = Pulse::default();
        for _ in 0..MOST {
            assert!(!pulse.is_silent());
        }
        pulse.set_dark(true);
        for _ in 0..=MOST {
            assert!(!pulse.is_silent());
        }

        // It has as long as always to come back.
        pulse.set_dark(false);
        for _ in 0..MOST {
            assert!(!pulse.is_silent());
        }
        assert!(pulse.is_silent());
    }

    #[test]
    fn a_window_that_never_answers_is_noticed() {
        let (give_up, noticed) = mpsc::channel();
        let pulse = Pulse::default();
        watch(pulse, PAUSE, move || give_up.send(()).unwrap()).unwrap();

        noticed.recv_timeout(PATIENCE).unwrap();
    }
}
