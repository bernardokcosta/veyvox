//! Makes pieces of what a device hears.

use std::time::Duration;

use crate::{PIECE, PIECE_TIME, RATE, resample::Resampler};

/// Makes pieces of `N` samples, which are 10 ms with one or two channels, of the frames of a
/// device: any rate, any number of channels, any number of them at a time.
#[derive(Debug)]
pub(crate) struct Intake<const N: usize> {
    channels: usize,
    rate: u32,
    resampler: Option<Resampler<2>>,
    piece: [f32; N],
    filled: usize,
}

impl<const N: usize> Intake<N> {
    const CHANNELS: usize = N / PIECE;

    pub(crate) fn new(channels: u16, rate: u32) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            rate,
            resampler: (rate != RATE).then(|| Resampler::new(rate, RATE)),
            piece: [0.0; N],
            filled: 0,
        }
    }

    /// Takes frames, of which the first was heard `age` ago. `hear` gets every piece that is
    /// complete, and how long ago its first sample was heard.
    pub(crate) fn push(
        &mut self,
        samples: &[f32],
        age: Duration,
        hear: &mut dyn FnMut(&mut [f32; N], Duration),
    ) {
        for (index, frame) in samples.chunks_exact(self.channels).enumerate() {
            let frame = mixed_down::<N>(frame);
            let Some(resampler) = &mut self.resampler else {
                self.add(frame, age.saturating_sub(length(index, RATE)), hear);
                continue;
            };

            let late = length(resampler.delay(), self.rate);
            resampler.push(frame);
            while let Some(frame) = self.resampler.as_mut().and_then(Resampler::take) {
                let age = (age + late).saturating_sub(length(index, self.rate));
                self.add(frame, age, hear);
            }
        }
    }

    fn add(
        &mut self,
        frame: [f32; 2],
        age: Duration,
        hear: &mut dyn FnMut(&mut [f32; N], Duration),
    ) {
        self.piece[self.filled..][..Self::CHANNELS].copy_from_slice(&frame[..Self::CHANNELS]);
        self.filled += Self::CHANNELS;
        if self.filled == N {
            self.filled = 0;
            hear(&mut self.piece, age + PIECE_TIME);
        }
    }
}

/// How long so many frames are.
pub(crate) fn length(frames: usize, rate: u32) -> Duration {
    Duration::from_micros(frames as u64 * 1_000_000 / u64::from(rate.max(1)))
}

/// One or two channels of the many a device may have. Microphones that hear with many are
/// all heard, of other sound the first two are left and right.
fn mixed_down<const N: usize>(frame: &[f32]) -> [f32; 2] {
    match (Intake::<N>::CHANNELS, frame) {
        (_, &[only]) => [only, only],
        (1, all) => {
            #[expect(clippy::cast_precision_loss, reason = "devices have few channels")]
            let middle = all.iter().sum::<f32>() / all.len() as f32;
            [middle, middle]
        }
        (_, &[left, right, ..]) => [left, right],
        (_, &[]) => [0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use veyvox_voice::testing::tone_at;

    fn milliseconds(age: Duration) -> f64 {
        age.as_secs_f64() * 1000.0
    }

    #[test]
    fn pieces_are_complete_whatever_a_device_gives_at_a_time() {
        let sound = tone_at(-20.0, 4800);
        let mut intake = Intake::<PIECE>::new(1, RATE);
        let mut heard = Vec::new();
        for samples in sound.chunks(133) {
            intake.push(samples, Duration::ZERO, &mut |piece, _| {
                heard.extend_from_slice(piece);
            });
        }

        assert_eq!(heard, sound);
    }

    #[test]
    fn all_channels_of_a_microphone_are_heard() {
        let mut heard = [0.0; PIECE];
        Intake::<PIECE>::new(4, RATE).push(
            &[0.1, 0.2, 0.3, 0.4].repeat(PIECE),
            Duration::ZERO,
            &mut |piece, _| heard = *piece,
        );

        assert!(heard.iter().all(|sample| (sample - 0.25).abs() < 1e-6));
    }

    #[rstest]
    #[case::one(1, [0.1, 0.1])]
    #[case::two(2, [0.1, 0.2])]
    #[case::six(6, [0.1, 0.2])]
    fn what_a_computer_plays_has_two_channels(#[case] channels: u16, #[case] heard: [f32; 2]) {
        let frame = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6];
        let mut last = [0.0; 2];
        Intake::<{ 2 * PIECE }>::new(channels, RATE).push(
            &frame[..channels.into()].repeat(PIECE),
            Duration::ZERO,
            &mut |piece, _| last = [piece[0], piece[1]],
        );

        assert_eq!(last, heard);
    }

    #[rstest]
    #[case::of_a_disc(44_100)]
    #[case::of_a_headset(16_000)]
    #[case::of_a_studio(192_000)]
    fn another_rate_gives_as_many_pieces_a_second(#[case] rate: u32) {
        let mut pieces = 0;
        Intake::<PIECE>::new(1, rate).push(
            &vec![0.0; rate as usize],
            Duration::ZERO,
            &mut |_, _| {
                pieces += 1;
            },
        );

        assert!((99..=100).contains(&pieces), "{pieces}");
    }

    #[test]
    fn a_piece_is_as_old_as_its_first_sample() {
        let mut intake = Intake::<PIECE>::new(1, RATE);
        let mut ages = Vec::new();
        // 5 ms that were heard 8 ms ago, then 20 ms of which the first was heard 23 ms ago.
        intake.push(&[0.0; 240], Duration::from_millis(8), &mut |_, _| {});
        intake.push(&[0.0; 960], Duration::from_millis(23), &mut |_, age| {
            ages.push(milliseconds(age));
        });

        // 5 ms before those 20, and 10 ms later.
        assert_eq!(ages.len(), 2);
        assert!((ages[0] - 28.0).abs() < 0.1, "{ages:?}");
        assert!((ages[1] - 18.0).abs() < 0.1, "{ages:?}");
    }
}
