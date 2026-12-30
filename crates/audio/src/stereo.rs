//! Sound of any kind, piece by piece, as speakers take it.

use crate::{RATE, resample::Resampler};

/// Rates that a sound for people can have.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=384_000;
/// How much of a channel in the middle or behind goes to each side.
const SHARED: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// How much of a channel goes to the left and to the right.
type Sides = [f32; 2];

const LEFT: Sides = [1.0, 0.0];
const RIGHT: Sides = [0.0, 1.0];
const MIDDLE: Sides = [SHARED, SHARED];
const BEHIND_LEFT: Sides = [SHARED, 0.0];
const BEHIND_RIGHT: Sides = [0.0, SHARED];
/// The channel for what is felt more than heard is left out, as everywhere.
const NOWHERE: Sides = [0.0, 0.0];

/// Makes frames of two channels at [`RATE`] of a stream that has others.
#[derive(Debug, Clone)]
pub struct ToStereo {
    rate: u32,
    sides: Vec<Sides>,
    resampler: Option<Resampler<2>>,
    /// How many new frames are only the way through the filter.
    early: u64,
}

impl ToStereo {
    /// For a stream like this. `None` if it is not made for people.
    #[must_use]
    pub fn new(rate: u32, channels: usize) -> Option<Self> {
        if !RATES.contains(&rate) {
            return None;
        }
        let resampler = (rate != RATE).then(|| Resampler::new(rate, RATE));
        let early = resampler.as_ref().map_or(0, |resampler| {
            resampler.delay() as u64 * u64::from(RATE) / u64::from(rate)
        });
        Some(Self {
            rate,
            sides: sides(channels)?,
            resampler,
            early,
        })
    }

    /// Whether it is for a stream like this.
    #[must_use]
    pub fn is_for(&self, rate: u32, channels: usize) -> bool {
        self.rate == rate && self.sides.len() == channels
    }

    /// Takes samples, one for each channel in turn, and adds the frames they become.
    pub fn push(&mut self, samples: &[f32], frames: &mut Vec<[f32; 2]>) {
        for samples in samples.chunks_exact(self.sides.len()) {
            let mut frame = [0.0; 2];
            for (sample, sides) in samples.iter().zip(&self.sides) {
                if sample.is_finite() {
                    frame[0] += sample * sides[0];
                    frame[1] += sample * sides[1];
                }
            }
            let Some(resampler) = &mut self.resampler else {
                frames.push(frame);
                continue;
            };
            resampler.push(frame);
            while let Some(frame) = resampler.take() {
                if self.early > 0 {
                    self.early -= 1;
                } else {
                    frames.push(frame);
                }
            }
        }
    }
}

/// Where the channels go, in the order that all codecs but few have them in.
fn sides(channels: usize) -> Option<Vec<Sides>> {
    let sides = match channels {
        1 => vec![[1.0, 1.0]],
        2 => vec![LEFT, RIGHT],
        3 => vec![LEFT, RIGHT, MIDDLE],
        4 => vec![LEFT, RIGHT, BEHIND_LEFT, BEHIND_RIGHT],
        5 => vec![LEFT, RIGHT, MIDDLE, BEHIND_LEFT, BEHIND_RIGHT],
        6 => vec![LEFT, RIGHT, MIDDLE, NOWHERE, BEHIND_LEFT, BEHIND_RIGHT],
        7 => vec![
            LEFT,
            RIGHT,
            MIDDLE,
            NOWHERE,
            MIDDLE,
            BEHIND_LEFT,
            BEHIND_RIGHT,
        ],
        8 => vec![
            LEFT,
            RIGHT,
            MIDDLE,
            NOWHERE,
            BEHIND_LEFT,
            BEHIND_RIGHT,
            BEHIND_LEFT,
            BEHIND_RIGHT,
        ],
        _ => return None,
    };
    // All at once must not be louder than one alone may be.
    let loudest: f32 = sides.iter().map(|side| side[0]).sum();
    let share = loudest.max(1.0).recip();
    Some(
        sides
            .into_iter()
            .map(|side| side.map(|part| part * share))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn frames(rate: u32, channels: usize, samples: &[f32]) -> Vec<[f32; 2]> {
        let mut frames = Vec::new();
        ToStereo::new(rate, channels)
            .unwrap()
            .push(samples, &mut frames);
        frames
    }

    #[test]
    fn one_channel_is_heard_on_both_sides() {
        assert_eq!(frames(RATE, 1, &[0.5, -0.25]), [[0.5, 0.5], [-0.25, -0.25]]);
    }

    #[test]
    fn two_channels_stay_as_they_are() {
        assert_eq!(frames(RATE, 2, &[0.5, -0.25]), [[0.5, -0.25]]);
    }

    #[rstest]
    fn many_channels_are_never_too_loud(#[values(3, 4, 5, 6, 7, 8)] channels: usize) {
        let frames = frames(RATE, channels, &vec![1.0; channels]);
        let [left, right] = frames[0];
        assert!((left - 1.0).abs() < 1e-6 && (right - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_voice_in_the_middle_is_heard_on_both_sides() {
        let frames = frames(RATE, 6, &[0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        let [left, right] = frames[0];
        assert!(left > 0.2 && (left - right).abs() < 1e-6);
    }

    #[test]
    fn another_rate_takes_as_long_and_comes_in_pieces() {
        let mut stream = ToStereo::new(44_100, 1).unwrap();
        let mut frames = Vec::new();
        for _ in 0..100 {
            stream.push(&[0.5; 441], &mut frames);
        }
        // What is still in the filter is all that is missing.
        assert!(
            (47_900..=48_000).contains(&frames.len()),
            "{}",
            frames.len()
        );
        assert!((frames[20_000][0] - 0.5).abs() < 1e-3);
    }

    #[rstest]
    #[case(0, 2)]
    #[case(1_000, 2)]
    #[case(48_000, 0)]
    #[case(48_000, 9)]
    fn what_is_not_for_people_is_refused(#[case] rate: u32, #[case] channels: usize) {
        assert!(ToStereo::new(rate, channels).is_none());
    }
}
