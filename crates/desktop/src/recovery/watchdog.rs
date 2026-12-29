//! Notices a window that does not answer any more. Nobody could close it, and nothing in it
//! could offer help.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

/// How often the thread of the window gives a sign of life, and how often somebody looks.
pub(crate) const BEAT: Duration = Duration::from_secs(5);
/// So many times it may stay silent, which is about 40 seconds. Times are counted, because a
/// computer that sleeps asks nobody.
const MOST: u32 = 8;

/// How often somebody looked since the thread of the window last answered.
#[derive(Clone, Default)]
pub(crate) struct Pulse(Arc<AtomicU32>);

impl Pulse {
    /// The thread of the window is alive.
    pub(crate) fn answer(&self) {
        self.0.store(0, Ordering::Relaxed);
    }

    /// Says whether nobody has answered for too long.
    fn is_silent(&self) -> bool {
        self.0.fetch_add(1, Ordering::Relaxed) >= MOST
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
    fn a_window_that_never_answers_is_noticed() {
        let (give_up, noticed) = mpsc::channel();
        let pulse = Pulse::default();
        watch(pulse, PAUSE, move || give_up.send(()).unwrap()).unwrap();

        noticed.recv_timeout(PATIENCE).unwrap();
    }
}
