//! How the computer shares its time: how long it has been on, when it sleeps, and how much
//! of it the app gets.

use std::time::Duration;

/// How long the computer has been on, the time that it slept included. It never goes back,
/// whatever somebody does to the clock.
#[must_use]
pub fn uptime() -> Duration {
    crate::system::power::uptime()
}

/// Lets calls go on without gaps while something heavy like a game has the computer.
/// Nothing is done where the app needs no more than others.
pub fn raise_priority() {
    crate::system::power::raise_priority();
}

/// What the computer is about to do, or did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    /// It falls asleep. There is about a second for whatever has to happen before.
    Sleeps,
    /// It is awake again. What was connected is probably not any more.
    Woke,
    /// Every screen went dark, so that nobody sees anything. Only Windows tells.
    Dark,
    /// There is something to see again.
    Lit,
}

/// Tells about sleep and dark screens until this is dropped.
pub struct PowerWatch {
    _watch: crate::system::power::Watch,
}

impl PowerWatch {
    /// `tell` is called from any thread and must not wait. `None` if the system tells
    /// nothing. Needs a tokio runtime, and on macOS the main thread.
    pub fn new(tell: impl Fn(Power) + Send + Sync + 'static) -> Option<Self> {
        crate::system::power::watch(Box::new(tell))
            .inspect_err(|error| tracing::warn!(%error, "nobody tells when the computer sleeps"))
            .ok()
            .map(|watch| Self { _watch: watch })
    }
}

/// Keeps the screen on until this is dropped, although nobody touches anything.
pub struct Awake {
    _awake: crate::system::power::Awake,
}

impl Awake {
    /// `why` is for whoever asks the system what keeps the screen on. `None` if the system
    /// does not do it. Needs a tokio runtime.
    #[must_use]
    pub fn new(why: &str) -> Option<Self> {
        crate::system::power::keep_awake(why)
            .inspect_err(|error| tracing::warn!(%error, "the screen can go dark"))
            .ok()
            .map(|awake| Self { _awake: awake })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_goes_on() {
        let before = uptime();
        std::thread::sleep(Duration::from_millis(20));
        let between = uptime().saturating_sub(before);

        assert!(before > Duration::from_secs(1));
        assert!(between >= Duration::from_millis(15) && between < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn an_app_that_wants_to_know_can_end() {
        // Whether there is somebody who tells depends on the computer.
        drop(PowerWatch::new(|_| {}));
    }

    #[tokio::test]
    async fn a_screen_that_was_kept_on_can_go_dark_again() {
        drop(Awake::new("A test"));
    }
}
