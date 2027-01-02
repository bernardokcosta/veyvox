//! Lowers a share step by step while this computer or its upload cannot keep up with it, and
//! raises it again once they can.
//!
//! An overloaded encoder drops resolution by itself, recovers, tries again and drops again,
//! which viewers see as a picture that keeps blurring and stalling. Holding less for a while
//! frees the computer for the game that is shared and for the call's sound.

use std::time::Duration;

/// How much has to come together, without a good read in between: a loading screen is not a
/// trend.
const ENOUGH: u8 = 6;
/// What a read adds to it in which something was short.
const SHORT: u8 = 2;
/// What one adds in which hardly anything came through. Who watches sees it stand still.
const BAD: u8 = 3;
/// How long it has to go well before the next step up is tried; doubles each time that fails.
const RECOVERY: Duration = Duration::from_secs(60);
const MOST_RECOVERY: Duration = Duration::from_mins(15);
/// A step up that is too much again within this time was one too many.
const FAILED_RECOVERY: Duration = Duration::from_secs(60);

/// How a share did since the last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strain {
    /// Something was not enough for it.
    pub is_short: bool,
    /// It was by far not enough.
    pub is_bad: bool,
    /// The step above could be enough now.
    pub may_rise: bool,
}

/// Decides how many steps a share is lowered. Read it every [`Governor::READ_EVERY`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Governor {
    step: usize,
    short: u8,
    healthy_since: Option<Duration>,
    recovery: Duration,
    raised_at: Option<Duration>,
}

impl Default for Governor {
    fn default() -> Self {
        Self {
            step: 0,
            short: 0,
            healthy_since: None,
            recovery: RECOVERY,
            raised_at: None,
        }
    }
}

impl Governor {
    /// How often it wants to know how the share does.
    pub const READ_EVERY: Duration = Duration::from_secs(2);

    /// How many steps below the first it is. Zero while everything is as it was chosen.
    #[must_use]
    pub const fn step(&self) -> usize {
        self.step
    }

    /// How the share did, and how many steps there are. True if [`step`](Self::step) is
    /// another one now.
    pub fn read(&mut self, strain: Strain, steps: usize, now: Duration) -> bool {
        let before = self.step;
        // Another choice can have fewer of them.
        self.step = before.min(steps.saturating_sub(1));
        if strain.is_bad {
            self.short(BAD, steps, now);
        } else if strain.is_short {
            self.short(SHORT, steps, now);
        } else {
            self.healthy(strain.may_rise, now);
        }
        self.step != before
    }

    fn short(&mut self, weight: u8, steps: usize, now: Duration) {
        self.healthy_since = None;
        self.short += weight;
        if self.short < ENOUGH {
            return;
        }
        self.short = 0;
        if self.step + 1 >= steps {
            return;
        }
        let raised_at = self.raised_at.take();
        if raised_at.is_some_and(|at| now.saturating_sub(at) < FAILED_RECOVERY) {
            self.recovery = (self.recovery * 2).min(MOST_RECOVERY);
        }
        self.step += 1;
    }

    fn healthy(&mut self, may_rise: bool, now: Duration) {
        self.short = 0;
        if self.step == 0 {
            return;
        }
        let since = *self.healthy_since.get_or_insert(now);
        if !may_rise || now.saturating_sub(since) < self.recovery {
            return;
        }
        self.step -= 1;
        self.healthy_since = None;
        self.raised_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Strain = Strain {
        is_short: true,
        is_bad: false,
        may_rise: false,
    };
    const BAD: Strain = Strain {
        is_bad: true,
        ..SHORT
    };
    const WELL: Strain = Strain {
        is_short: false,
        is_bad: false,
        may_rise: true,
    };

    /// Reads that all say the same, one after the other.
    struct Reads {
        governor: Governor,
        now: Duration,
        steps: usize,
    }

    impl Reads {
        fn of(steps: usize) -> Self {
            Self {
                governor: Governor::default(),
                now: Duration::ZERO,
                steps,
            }
        }

        fn read(&mut self, strain: Strain, times: usize) -> usize {
            for _ in 0..times {
                self.governor.read(strain, self.steps, self.now);
                self.now += Governor::READ_EVERY;
            }
            self.governor.step()
        }
    }

    #[test]
    fn a_short_spike_changes_nothing_and_a_long_one_does() {
        let mut reads = Reads::of(3);
        assert_eq!(reads.read(SHORT, 2), 0);
        assert_eq!(reads.read(WELL, 1), 0);
        assert_eq!(reads.read(SHORT, 2), 0);
        assert_eq!(reads.read(SHORT, 1), 1);
        assert_eq!(reads.read(SHORT, 3), 2);
        assert_eq!(reads.read(SHORT, 30), 2);
    }

    #[test]
    fn a_share_that_stands_still_does_not_wait_as_long() {
        let mut reads = Reads::of(3);
        assert_eq!(reads.read(BAD, 1), 0);
        assert_eq!(reads.read(WELL, 1), 0);
        assert_eq!(reads.read(BAD, 2), 1);
        assert_eq!(reads.read(BAD, 2), 2);
    }

    #[test]
    fn it_goes_back_step_by_step_and_waits_longer_after_a_failure() {
        let mut reads = Reads::of(3);
        assert_eq!(reads.read(SHORT, 6), 2);
        assert_eq!(reads.read(WELL, 31), 1);
        assert_eq!(reads.read(SHORT, 3), 2);
        assert_eq!(reads.read(WELL, 31), 2);
        assert_eq!(reads.read(WELL, 30), 1);
    }

    #[test]
    fn it_stays_while_the_step_above_cannot_work() {
        let mut reads = Reads::of(3);
        reads.read(SHORT, 3);
        let stuck = Strain {
            may_rise: false,
            ..WELL
        };

        assert_eq!(reads.read(stuck, 100), 1);
        assert_eq!(reads.read(WELL, 1), 0);
    }

    #[test]
    fn a_choice_with_fewer_steps_ends_at_its_last() {
        let mut reads = Reads::of(5);
        assert_eq!(reads.read(SHORT, 12), 4);
        reads.steps = 2;

        assert_eq!(reads.read(WELL, 1), 1);
    }
}
