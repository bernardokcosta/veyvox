//! A number that never jumps.

use std::time::Duration;

use crate::RATE;

/// Closer than this to its goal, a ramp is there: nobody hears the rest.
const THERE: f64 = 1e-5;

/// Comes closer to a goal with every sample, fast at first, like `setTargetAtTime` of Web
/// Audio. A volume that jumps is heard as a click.
#[derive(Debug, Clone)]
pub struct Ramp {
    // With 32 bits the last steps are too small to change it, and it never arrives.
    now: f64,
    goal: f64,
    share: f64,
}

impl Ramp {
    /// Stands at a number. After `time` it is two thirds of the way to another one.
    #[must_use]
    pub fn new(now: f32, time: Duration) -> Self {
        Self {
            now: now.into(),
            goal: now.into(),
            share: -(-1.0 / (time.as_secs_f64() * f64::from(RATE))).exp_m1(),
        }
    }

    /// Goes to another number.
    pub fn aim(&mut self, goal: f32) {
        self.goal = goal.into();
    }

    /// The number for the next sample.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "it lies between two f32 numbers"
    )]
    #[expect(clippy::should_implement_trait, reason = "it has no end")]
    pub fn next(&mut self) -> f32 {
        let left = self.goal - self.now;
        if left.abs() < THERE {
            self.now = self.goal;
        } else {
            self.now += left * self.share;
        }
        self.now as f32
    }

    /// The largest number it still goes through.
    #[expect(clippy::cast_possible_truncation, reason = "both came from an f32")]
    #[must_use]
    pub fn most(&self) -> f32 {
        self.now.max(self.goal) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_thirds_are_done_after_its_time_and_all_soon() {
        let mut ramp = Ramp::new(0.0, Duration::from_millis(15));
        ramp.aim(1.0);

        let after_its_time = (0..720).map(|_| ramp.next()).last().unwrap();
        let later = (0..48_000).map(|_| ramp.next()).last().unwrap();

        assert!((after_its_time - 0.632).abs() < 0.001, "{after_its_time}");
        assert!((later - 1.0).abs() < f32::EPSILON, "{later}");
    }
}
