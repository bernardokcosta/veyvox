//! Fills what a device plays with pieces.

use std::time::Duration;

use crate::{PIECE, RATE, StereoPiece, intake::length, resample::Resampler};

/// Gives a device frames as it wants them, any rate, any number of channels, any number of
/// them at a time, and asks for a piece only when nothing is left of the one before.
#[derive(Debug)]
pub(crate) struct Outlet {
    channels: usize,
    rate: u32,
    resampler: Option<Resampler<2>>,
    piece: StereoPiece,
    /// How many frames of it were played.
    played: usize,
}

impl Outlet {
    pub(crate) fn new(channels: u16, rate: u32) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            rate,
            resampler: (rate != RATE).then(|| Resampler::new(RATE, rate)),
            piece: [0.0; 2 * PIECE],
            played: PIECE,
        }
    }

    /// Fills frames, of which the first is heard after `until`. `fill` writes every piece that
    /// is needed for them, and learns when its first sample will be heard.
    pub(crate) fn fill(
        &mut self,
        samples: &mut [f32],
        until: Duration,
        fill: &mut dyn FnMut(&mut StereoPiece, Duration),
    ) {
        for (index, frame) in samples.chunks_exact_mut(self.channels).enumerate() {
            let until = until + length(index, self.rate);
            let next = self.next(until, fill);
            spread(next, frame);
        }
    }

    fn next(
        &mut self,
        until: Duration,
        fill: &mut dyn FnMut(&mut StereoPiece, Duration),
    ) -> [f32; 2] {
        let Some(delay) = self.resampler.as_ref().map(Resampler::delay) else {
            return self.next_of_piece(until, fill);
        };

        loop {
            if let Some(frame) = self.resampler.as_mut().and_then(Resampler::take) {
                return frame;
            }

            let frame = self.next_of_piece(until + length(delay, RATE), fill);
            if let Some(resampler) = &mut self.resampler {
                resampler.push(frame);
            }
        }
    }

    fn next_of_piece(
        &mut self,
        until: Duration,
        fill: &mut dyn FnMut(&mut StereoPiece, Duration),
    ) -> [f32; 2] {
        if self.played == PIECE {
            self.played = 0;
            // Who does not write anything is not heard twice.
            self.piece.fill(0.0);
            fill(&mut self.piece, until);
        }
        let frame = self.piece.as_chunks::<2>().0[self.played];
        self.played += 1;
        frame
    }
}

/// Gives left and right to the channels of a device. More than two begin with them on every
/// system, and stay silent otherwise.
fn spread([left, right]: [f32; 2], frame: &mut [f32]) {
    match frame {
        [only] => *only = f32::midpoint(left, right),
        [first, second, others @ ..] => {
            *first = left;
            *second = right;
            others.fill(0.0);
        }
        [] => {}
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::one(1, &[0.2])]
    #[case::two(2, &[0.1, 0.3])]
    #[case::six(6, &[0.1, 0.3, 0.0, 0.0, 0.0, 0.0])]
    fn every_number_of_channels_is_filled(#[case] channels: u16, #[case] frame: &[f32]) {
        let mut samples = vec![9.0; usize::from(channels) * 100];
        Outlet::new(channels, RATE).fill(&mut samples, Duration::ZERO, &mut |piece, _| {
            for frame in piece.as_chunks_mut::<2>().0 {
                *frame = [0.1, 0.3];
            }
        });

        for played in samples.chunks(channels.into()) {
            for (played, expected) in played.iter().zip(frame) {
                assert!((played - expected).abs() < 1e-6, "{played} {expected}");
            }
        }
    }

    #[test]
    fn a_piece_is_asked_for_only_when_it_is_needed() {
        let mut outlet = Outlet::new(2, RATE);
        let mut asked = Vec::new();
        for _ in 0..6 {
            let mut count = 0;
            outlet.fill(&mut [0.0; 2 * 240], Duration::ZERO, &mut |_, _| count += 1);
            asked.push(count);
        }

        assert_eq!(asked, [1, 0, 1, 0, 1, 0]);
    }

    #[test]
    fn it_is_known_when_a_piece_is_heard() {
        let mut untils = Vec::new();
        Outlet::new(2, RATE).fill(
            &mut [0.0; 2 * 960],
            Duration::from_millis(20),
            &mut |_, until| untils.push(until),
        );

        assert_eq!(untils, [20, 30].map(Duration::from_millis));
    }

    #[rstest]
    #[case::of_a_disc(44_100)]
    #[case::of_a_headset(16_000)]
    #[case::of_a_studio(192_000)]
    fn another_rate_takes_as_many_pieces_a_second(#[case] rate: u32) {
        let mut pieces = 0;
        Outlet::new(1, rate).fill(
            &mut vec![0.0; rate as usize],
            Duration::ZERO,
            &mut |_, _| {
                pieces += 1;
            },
        );

        assert!((100..=101).contains(&pieces), "{pieces}");
    }

    #[test]
    fn who_writes_nothing_is_silent() {
        let mut samples = [9.0; 2 * PIECE];
        let mut outlet = Outlet::new(2, RATE);
        outlet.fill(&mut samples, Duration::ZERO, &mut |piece, _| {
            piece.fill(0.5);
        });
        outlet.fill(&mut samples, Duration::ZERO, &mut |_, _| {});

        assert_eq!(samples, [0.0; 2 * PIECE]);
    }
}
