//! What keeps sound from being cut off at full scale.

use crate::RATE;

/// Nothing below it is changed: 1 dB under full scale.
const KNEE: f32 = 0.891;
/// How much of what was taken away comes back with every sample, 63 % in 50 ms. Much faster
/// would bend deep voices, whose waves are 10 ms long.
#[expect(clippy::cast_precision_loss, reason = "far below 2^24")]
const RELEASE: f32 = 1.0 / (0.05 * RATE as f32);
/// Closer than this to 1, the volume is 1 again.
const REST: f32 = 1e-3;

/// Turns the volume down at once where sound is too loud, and slowly up again.
#[derive(Debug, Clone)]
pub struct Limiter {
    gain: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter {
    /// Nothing was too loud yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { gain: 1.0 }
    }

    /// What to multiply a sample with, or all samples of the same moment, of which `peak` is
    /// the loudest. The result is always below full scale.
    #[must_use]
    pub fn next(&mut self, peak: f32) -> f32 {
        let gain = self.gain + (1.0 - self.gain) * RELEASE;
        let gain = if gain > 1.0 - REST { 1.0 } else { gain };
        self.gain = if peak > KNEE {
            gain.min(bent(peak) / peak)
        } else {
            gain
        };
        self.gain
    }

    /// Whether it changes nothing at the moment.
    #[must_use]
    pub fn is_resting(&self) -> bool {
        self.gain >= 1.0
    }
}

/// Where a peak ends up: the louder, the closer to 1.
fn bent(peak: f32) -> f32 {
    let room = 1.0 - KNEE;
    1.0 - room * (-(peak - KNEE) / room).exp()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::silence(0.0)]
    #[case::a_loud_voice(0.89)]
    fn what_is_not_too_loud_is_left_alone(#[case] peak: f32) {
        assert_eq!(Limiter::new().next(peak).to_bits(), 1.0_f32.to_bits());
    }

    #[rstest]
    #[case::just_above(0.95)]
    #[case::full_scale(1.0)]
    #[case::twice(2.0)]
    #[case::far_too_loud(100.0)]
    fn nothing_goes_over_full_scale(#[case] peak: f32) {
        let loudest = peak * Limiter::new().next(peak);

        assert!(loudest > KNEE && loudest <= 1.0, "{loudest}");
    }

    #[test]
    fn it_lets_go_slowly() {
        let mut limiter = Limiter::new();
        let held = limiter.next(2.0);
        let soon = (0..480).map(|_| limiter.next(0.1)).last().unwrap();
        let later = (0..24_000).map(|_| limiter.next(0.1)).last().unwrap();

        assert!(soon > held && soon < 0.7, "{held} {soon}");
        assert!(limiter.is_resting(), "{later}");
    }
}
