use std::time::Duration;

use crate::{Limiter, Ramp};

/// How long a change takes, as in the web client.
const RAMP: Duration = Duration::from_millis(100);
/// The loudest a volume can be, in percent.
const MOST: u16 = 200;

/// Makes a microphone quieter or louder.
///
/// A change is a ramp, so that it does not click. What gets too loud is held below full
/// scale instead of being cut off there.
#[derive(Debug, Clone)]
pub struct Volume {
    gain: Ramp,
    limiter: Limiter,
}

impl Volume {
    /// A volume in percent, at most 200.
    #[must_use]
    pub fn new(percent: u16) -> Self {
        Self {
            gain: Ramp::new(gain(percent), RAMP),
            limiter: Limiter::new(),
        }
    }

    /// Goes to another volume.
    pub fn set(&mut self, percent: u16) {
        self.gain.aim(gain(percent));
    }

    /// Changes samples, however many there are.
    pub fn process(&mut self, samples: &mut [f32]) {
        // What is not made louder cannot get too loud, and is only as bent as it came.
        let can_be_too_loud = self.gain.most() > 1.0 || !self.limiter.is_resting();
        for sample in samples {
            *sample *= self.gain.next();
            if can_be_too_loud {
                *sample *= self.limiter.next(sample.abs());
            }
        }
    }
}

/// What samples are multiplied with for a volume in percent.
#[must_use]
pub fn gain(percent: u16) -> f32 {
    f32::from(percent.min(MOST)) / 100.0
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::PIECE;

    /// The last sample of two seconds of the same number.
    fn settled(volume: &mut Volume, sample: f32) -> f32 {
        let mut last = 0.0;
        for _ in 0..200 {
            let mut piece = [sample; PIECE];
            volume.process(&mut piece);
            last = piece[PIECE - 1];
        }
        last
    }

    #[rstest]
    #[case::nothing(0, 0.0)]
    #[case::half(50, 0.2)]
    #[case::unchanged(100, 0.4)]
    #[case::twice(200, 0.8)]
    #[case::never_more_than_twice(1000, 0.8)]
    fn it_is_in_percent(#[case] percent: u16, #[case] heard: f32) {
        let sample = settled(&mut Volume::new(percent), 0.4);

        assert!((sample - heard).abs() < 1e-6, "{sample}");
    }

    #[test]
    fn a_change_does_not_click() {
        let mut volume = Volume::new(100);
        volume.set(0);
        let mut piece = [1.0; PIECE];
        volume.process(&mut piece);

        let steepest = piece
            .windows(2)
            .map(|two| (two[0] - two[1]).abs())
            .fold(1.0 - piece[0], f32::max);
        assert!(steepest < 0.001, "{steepest}");
        assert!(settled(&mut volume, 1.0).abs() < 1e-6);
    }

    #[test]
    fn what_gets_too_loud_stays_below_full_scale_and_keeps_its_sign() {
        let mut volume = Volume::new(200);
        let mut piece = [0.9; PIECE];
        piece[1] = -0.9;
        volume.process(&mut piece);

        assert!(piece.iter().all(|sample| sample.abs() <= 1.0));
        assert!(piece[0] > 0.9 && piece[1] < -0.9, "{:?}", &piece[..2]);
    }

    #[test]
    fn a_loud_microphone_that_is_not_made_louder_is_left_alone() {
        let mut piece = [0.99; PIECE];
        Volume::new(100).process(&mut piece);

        assert_eq!(piece, [0.99; PIECE]);
    }
}
