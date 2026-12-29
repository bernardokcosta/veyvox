//! Lowers the pictures per second of a share while this computer cannot keep up with
//! encoding it, and raises them again once it can.
//!
//! An overloaded encoder drops resolution by itself, recovers, tries again and drops again,
//! which viewers see as a picture that keeps blurring and stalling. Holding a lower rate
//! for a while frees the computer for the game that is shared and for the call's sound.

use std::time::Duration;

/// How many reads in a row have to be bad: a loading screen is not a trend.
const OVERLOADED_READS: u8 = 3;
/// How long it has to go well before the next rate up is tried; doubles each time that fails.
const RECOVERY: Duration = Duration::from_secs(60);
const MOST_RECOVERY: Duration = Duration::from_mins(15);
/// A step up that is too much again within this time was one too many.
const FAILED_RECOVERY: Duration = Duration::from_secs(60);
const STEPS: [u32; 2] = [30, 20];

/// Decides about the rate of a share. Read it every [`Governor::READ_EVERY`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Governor {
    most: Option<u32>,
    overloaded: u8,
    healthy_since: Option<Duration>,
    recovery: Duration,
    raised_at: Option<Duration>,
}

impl Default for Governor {
    fn default() -> Self {
        Self {
            most: None,
            overloaded: 0,
            healthy_since: None,
            recovery: RECOVERY,
            raised_at: None,
        }
    }
}

impl Governor {
    /// How often it wants to know how the encoder does.
    pub const READ_EVERY: Duration = Duration::from_secs(4);

    /// The most pictures per second at the moment. `None` while the choice of the person counts.
    #[must_use]
    pub const fn most(&self) -> Option<u32> {
        self.most
    }

    /// Whether the encoder was short of time since the last read, and the chosen rate.
    /// True if [`most`](Self::most) is another one now.
    pub fn read(&mut self, is_overloaded: bool, chosen: u32, now: Duration) -> bool {
        let before = self.most;
        if is_overloaded {
            self.overloaded(chosen, now);
        } else {
            self.healthy(chosen, now);
        }
        self.most != before
    }

    fn overloaded(&mut self, chosen: u32, now: Duration) {
        self.healthy_since = None;
        self.overloaded += 1;
        if self.overloaded < OVERLOADED_READS {
            return;
        }
        self.overloaded = 0;
        let next = steps(chosen).find(|step| self.most.is_none_or(|most| *step < most));
        let Some(next) = next else {
            return;
        };
        let raised_at = self.raised_at.take();
        if raised_at.is_some_and(|at| now.saturating_sub(at) < FAILED_RECOVERY) {
            self.recovery = (self.recovery * 2).min(MOST_RECOVERY);
        }
        self.most = Some(next);
    }

    fn healthy(&mut self, chosen: u32, now: Duration) {
        self.overloaded = 0;
        let Some(most) = self.most else {
            return;
        };
        let since = *self.healthy_since.get_or_insert(now);
        if now.saturating_sub(since) < self.recovery {
            return;
        }
        self.most = steps(chosen).take_while(|step| *step > most).last();
        self.healthy_since = None;
        self.raised_at = Some(now);
    }
}

/// The rates below the chosen one, highest first.
fn steps(chosen: u32) -> impl Iterator<Item = u32> {
    STEPS.into_iter().filter(move |step| *step < chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads that all say the same, one after the other.
    struct Reads {
        governor: Governor,
        now: Duration,
        chosen: u32,
    }

    impl Reads {
        fn of(chosen: u32) -> Self {
            Self {
                governor: Governor::default(),
                now: Duration::ZERO,
                chosen,
            }
        }

        fn read(&mut self, is_overloaded: bool, times: usize) -> Option<u32> {
            for _ in 0..times {
                self.governor.read(is_overloaded, self.chosen, self.now);
                self.now += Governor::READ_EVERY;
            }
            self.governor.most()
        }
    }

    #[test]
    fn a_short_spike_changes_nothing_and_a_long_one_does() {
        let mut reads = Reads::of(60);
        assert_eq!(reads.read(true, 2), None);
        assert_eq!(reads.read(false, 1), None);
        assert_eq!(reads.read(true, 2), None);
        assert_eq!(reads.read(true, 1), Some(30));
        assert_eq!(reads.read(true, 3), Some(20));
        assert_eq!(reads.read(true, 30), Some(20));
    }

    #[test]
    fn it_never_holds_at_or_above_the_chosen_rate() {
        assert_eq!(Reads::of(30).read(true, 3), Some(20));
        assert_eq!(Reads::of(15).read(true, 30), None);
    }

    #[test]
    fn it_goes_back_step_by_step_and_waits_longer_after_a_failure() {
        let mut reads = Reads::of(60);
        assert_eq!(reads.read(true, 6), Some(20));
        assert_eq!(reads.read(false, 16), Some(30));
        assert_eq!(reads.read(true, 3), Some(20));
        assert_eq!(reads.read(false, 16), Some(20));
        assert_eq!(reads.read(false, 15), Some(30));
    }
}
