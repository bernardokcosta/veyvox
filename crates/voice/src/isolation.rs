use std::{fmt, time::Duration};

use nnnoiseless::DenoiseState;

use crate::{PIECE, PIECE_TIME};

/// `RNNoise` was trained on samples of 16 bits and wants them as large as those.
const SCALE: f32 = 32_768.0;

/// Leaves only voices of what a microphone hears, with `RNNoise`.
pub struct Isolation {
    state: Box<DenoiseState<'static>>,
    noisy: [f32; PIECE],
}

impl fmt::Debug for Isolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Isolation").finish_non_exhaustive()
    }
}

impl Default for Isolation {
    fn default() -> Self {
        Self::new()
    }
}

impl Isolation {
    /// How much later the voice comes out: a piece is only done when the next one is known.
    pub const DELAY: Duration = PIECE_TIME;

    /// Has heard nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: DenoiseState::new(),
            noisy: [0.0; PIECE],
        }
    }

    /// Replaces a piece by the voice in the piece before it, and tells how sure it is that
    /// there is one, from 0 to 1.
    pub fn process(&mut self, piece: &mut [f32; PIECE]) -> f32 {
        for (noisy, &sample) in self.noisy.iter_mut().zip(piece.iter()) {
            // One sample that is no number would silence the microphone until the end.
            *noisy = if sample.is_finite() {
                sample * SCALE
            } else {
                0.0
            };
        }
        let voice = self.state.process_frame(piece, &self.noisy);
        for sample in piece {
            *sample /= SCALE;
        }
        voice
    }
}

const _: () = assert!(DenoiseState::FRAME_SIZE == PIECE);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        level::{decibels, mean_square},
        testing::{noise, tones},
    };

    fn isolated(sound: &[f32]) -> Vec<f32> {
        let mut isolation = Isolation::new();
        let mut out = Vec::new();
        for piece in sound.as_chunks::<PIECE>().0 {
            let mut piece = *piece;
            isolation.process(&mut piece);
            out.extend_from_slice(&piece);
        }
        out
    }

    /// The levels of what goes in and what comes out, without the first half, in which it
    /// gets to know the noise.
    fn levels(sound: &[f32]) -> (f32, f32) {
        let out = isolated(sound);
        let half = out.len() / 2;
        (
            decibels(mean_square(&sound[half..])),
            decibels(mean_square(&out[half..])),
        )
    }

    /// A deep vowel: many multiples of one tone, louder and quieter like syllables.
    fn vowel() -> Vec<f32> {
        let parts: Vec<(f32, f32)> = (1_u8..20)
            .map(|n| (130.0 * f32::from(n), 0.1 / f32::from(n)))
            .collect();
        let syllables = tones(&[(2.0, 1.0)], 4 * 48_000);
        tones(&parts, 4 * 48_000)
            .iter()
            .zip(syllables)
            .map(|(sample, loud)| sample * loud.abs())
            .collect()
    }

    #[test]
    fn noise_goes() {
        let (before, after) = levels(&noise(0.05, 4 * 48_000));

        assert!(after < before - 15.0, "{before} dB became {after} dB");
    }

    #[test]
    fn what_sounds_like_a_voice_stays_as_loud_as_it_was() {
        let (before, after) = levels(&vowel());

        assert!(
            (before - after).abs() < 3.0,
            "{before} dB became {after} dB"
        );
    }

    #[test]
    fn it_is_one_piece_late() {
        let sound = vowel();
        let out = isolated(&sound);
        let wrong = |pieces: usize| {
            let late = pieces * PIECE;
            let left: Vec<f32> = out[late..].iter().zip(&sound).map(|(a, b)| a - b).collect();
            decibels(mean_square(&left))
        };

        let [none, one, two] = [0, 1, 2].map(wrong);
        assert!(one < none - 6.0 && one < two - 6.0, "{none} {one} {two} dB");
        assert_eq!(Isolation::DELAY, Duration::from_millis(10));
    }

    #[test]
    fn a_sample_that_is_no_number_does_not_stay() {
        let mut isolation = Isolation::new();
        let mut piece = [f32::NAN; PIECE];
        isolation.process(&mut piece);
        isolation.process(&mut piece);

        assert!(piece.iter().all(|sample| sample.is_finite()));
    }
}
