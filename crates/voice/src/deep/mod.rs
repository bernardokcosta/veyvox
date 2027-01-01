//! A filter that learned what voices are: `DeepFilterNet3`, run by [`network`] on the
//! frequencies of [`spectrum`].

mod layers;
mod network;
mod spectrum;

use std::{collections::VecDeque, fmt, time::Duration};

use realfft::num_complex::Complex32;

use self::{
    network::{BANDS, FINE, Network, Said, TAPS},
    spectrum::{FREQUENCIES, Moment, SILENCE, Spectrum},
};
use crate::{PIECE, level::mean_square};

/// The model. Who uses it says so: it is four megabytes.
pub const MODEL: &[u8] = include_bytes!("../../model/deep-filter-net-3.bin");

/// How many moments it looks ahead.
const AHEAD: usize = 2;
/// How many pieces a voice comes out after it came in: a window more than it looks ahead.
const LATE: usize = AHEAD + 1;
/// How many frequencies every band has. They are as far apart as an ear can tell.
const WIDTHS: [usize; BANDS] = [
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 5, 5, 7, 7, 8, 10, 12, 13, 15, 18, 20, 24, 28, 31, 37,
    42, 50, 56, 67,
];
/// How much of what it knows of the room stays from one piece to the next: about a second.
const STAYS: f32 = 0.99;
/// How loud every band is before it heard something, in dB, from the lowest to the highest.
const LOUD: (f32, f32) = (-60.0, -90.0);
/// The same for the lowest frequencies, as they are.
const LARGE: (f32, f32) = (0.001, 0.0001);
/// How much quieter it makes what is no voice: 30 dB. What is left hides its mistakes, and
/// nobody hears it below a voice.
const LEFT: f32 = 0.031_622_776;
/// Nothing is louder. It would take the numbers of the network out of their range for ever.
const LOUDEST: f32 = 4.0;
/// What is quieter is silence, and after so many pieces of it there is nothing to do.
const SILENT: f64 = 1e-7;
const DONE: usize = 6;

/// That is not the model for which this was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the model of the voice filter cannot be read")
    }
}

impl std::error::Error for Unreadable {}

/// Leaves only voices of what a microphone hears, with `DeepFilterNet3`. It takes out more than
/// [`crate::Isolation`] and leaves the voice more as it was, but works eight times as much:
/// [`crate::Cleaner`] chooses.
///
/// Every step is done for every piece. Leaving some out where a piece is clear or has no voice
/// saves time, but then the memories of the network miss a part, and the next words with them.
pub struct Deep {
    network: Network,
    spectrum: Spectrum,
    /// How loud every band is, in dB, over about a second.
    loud: [f32; BANDS],
    /// How large the lowest frequencies are over that time.
    large: [f32; FINE],
    /// What came last, from the oldest on.
    past: VecDeque<Box<Moment>>,
    silent: usize,
}

impl fmt::Debug for Deep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Deep").finish_non_exhaustive()
    }
}

/// From one value to another in even steps.
#[expect(clippy::cast_precision_loss, reason = "there are less than a hundred")]
fn steps<const COUNT: usize>((from, to): (f32, f32)) -> [f32; COUNT] {
    std::array::from_fn(|at| from + at as f32 * (to - from) / (COUNT - 1) as f32)
}

impl Deep {
    /// How much later the voice comes out.
    pub const DELAY: Duration = Duration::from_millis(10 * LATE as u64);

    /// Takes the model, which is in `model/` of this crate. That takes some milliseconds: never
    /// on the thread of the sound of an app.
    ///
    /// # Errors
    ///
    /// It is another file.
    pub fn new(model: &[u8]) -> Result<Self, Unreadable> {
        let moments = || Box::new(SILENCE);
        Ok(Self {
            network: Network::read(model)?,
            spectrum: Spectrum::new(),
            loud: steps(LOUD),
            large: steps(LARGE),
            past: std::iter::repeat_with(moments).take(TAPS).collect(),
            silent: 0,
        })
    }

    /// Replaces a piece by the voice in the one three before it.
    pub fn process(&mut self, piece: &mut [f32; PIECE]) {
        if mean_square(piece) < SILENT {
            self.silent += 1;
        } else {
            self.silent = 0;
        }
        if self.silent >= DONE {
            if self.silent == DONE {
                self.forget();
            }
            piece.fill(0.0);
            return;
        }

        let heard = piece.map(|sample| {
            if sample.is_finite() {
                sample.clamp(-LOUDEST, LOUDEST)
            } else {
                0.0
            }
        });
        self.past.rotate_left(1);
        if let Some(newest) = self.past.back_mut() {
            self.spectrum.there(&heard, newest);
        }
        let (bands, fine) = self.looked_at();
        self.network.hear(&bands, &fine);
        let said = self.network.say();
        let mut voice = self.filtered(&said);
        self.spectrum.back(&mut voice, piece);
    }

    /// What is special about the newest moment, compared with the second before it.
    fn looked_at(&mut self) -> ([f32; BANDS], [f32; 2 * FINE]) {
        let now = &self.past[TAPS - 1];
        let mut bands = [0.0; BANDS];
        let mut rest = &now[..];
        for ((band, loud), width) in bands.iter_mut().zip(&mut self.loud).zip(WIDTHS) {
            let (own, others) = rest.split_at(width);
            rest = others;
            #[expect(clippy::cast_precision_loss, reason = "a band has less than a hundred")]
            let power = own.iter().map(Complex32::norm_sqr).sum::<f32>() / width as f32;
            let level = 10.0 * (power + 1e-10).log10();
            *loud = level + STAYS * (*loud - level);
            *band = (level - *loud) / 40.0;
        }

        let mut fine = [0.0; 2 * FINE];
        let (real, imaginary) = fine.split_at_mut(FINE);
        let parts = real.iter_mut().zip(imaginary);
        for (((real, imaginary), large), frequency) in parts.zip(&mut self.large).zip(&now[..]) {
            let size = frequency.norm();
            *large = size + STAYS * (*large - size);
            if *large > 0.0 {
                let scale = large.sqrt().recip();
                *real = frequency.re * scale;
                *imaginary = frequency.im * scale;
            }
        }
        (bands, fine)
    }

    /// The moment that is due, with what was said of it.
    fn filtered(&self, said: &Said) -> Moment {
        let due = &self.past[TAPS - 1 - AHEAD];
        let mut voice = **due;
        let mut rest = &mut voice[..];
        for (share, width) in said.shares.iter().zip(WIDTHS) {
            let (own, others) = rest.split_at_mut(width);
            rest = others;
            for frequency in own {
                *frequency *= share;
            }
        }
        for (at, filter) in said.filters.iter().enumerate() {
            voice[at] = self
                .past
                .iter()
                .zip(filter.as_chunks::<2>().0)
                .map(|(moment, &[real, imaginary])| moment[at] * Complex32::new(real, imaginary))
                .sum();
        }
        for (voice, due) in voice.iter_mut().zip(due.iter()) {
            *voice = *voice * (1.0 - LEFT) + due * LEFT;
        }
        voice
    }

    /// It is as if it had heard nothing yet, but it knows the room.
    pub(crate) fn forget(&mut self) {
        self.network.forget();
        self.spectrum.forget();
        for moment in &mut self.past {
            **moment = SILENCE;
        }
    }
}

const _: () = assert!(FREQUENCIES > FINE);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        level::decibels,
        testing::{noise, syllables},
    };

    fn filtered(deep: &mut Deep, sound: &[f32]) -> Vec<f32> {
        let mut out = sound.to_vec();
        for piece in out.as_chunks_mut::<PIECE>().0 {
            deep.process(piece);
        }
        out
    }

    fn deep() -> Deep {
        Deep::new(MODEL).unwrap()
    }

    fn levels(sound: &[f32]) -> Vec<f32> {
        sound
            .as_chunks::<{ 10 * PIECE }>()
            .0
            .iter()
            .map(|part| decibels(mean_square(part)))
            .collect()
    }

    /// Made with the program of the authors, as `deep-filter-rt` 0.2.1 has it, with all steps
    /// done for every piece.
    #[test]
    fn does_what_the_original_does() {
        const ORIGINAL: [f32; 19] = [
            -19.1, -14.7, -30.1, -14.5, -19.6, -19.3, -14.5, -28.4, -14.1, -18.4, -18.7, -13.9,
            -28.7, -14.1, -19.1, -19.8, -14.7, -30.4, -14.7,
        ];
        let count = 200 * PIECE;
        let voice = syllables(0.2, count);
        let mixed: Vec<f32> = voice
            .iter()
            .zip(noise(0.06, count))
            .map(|(a, b)| a + b)
            .collect();
        let out = filtered(&mut deep(), &mixed);
        for (own, original) in levels(&out[LATE * PIECE..]).iter().zip(ORIGINAL) {
            assert!((own - original).abs() < 0.15, "{own} {original}");
        }
    }

    #[test]
    fn noise_goes() {
        let sound = noise(0.06, 300 * PIECE);
        let out = filtered(&mut deep(), &sound);
        let (before, after) = (levels(&sound), levels(&out));
        assert!(
            after[25] < before[25] - 25.0,
            "{} {}",
            before[25],
            after[25]
        );
    }

    #[test]
    fn a_voice_comes_out_three_pieces_later_and_as_loud() {
        let sound = syllables(0.2, 200 * PIECE);
        let out = filtered(&mut deep(), &sound);
        let (mut apart, mut all) = (0.0, 0.0);
        for (out, sample) in out[60 * PIECE + LATE * PIECE..]
            .iter()
            .zip(&sound[60 * PIECE..])
        {
            apart += (out - sample).powi(2);
            all += sample * sample;
        }
        // Any other delay makes this larger than one.
        assert!(apart < 0.2 * all, "{}", apart / all);
    }

    #[test]
    fn silence_costs_nothing_and_leaves_nothing_behind() {
        let mut deep = deep();
        filtered(&mut deep, &syllables(0.2, 50 * PIECE));
        filtered(&mut deep, &vec![0.0; 10 * PIECE]);
        assert!(deep.silent > DONE);
        let out = filtered(&mut deep, &[0.0; PIECE]);
        assert!(out.iter().all(|&sample| sample == 0.0));

        let out = filtered(&mut deep, &syllables(0.2, 50 * PIECE));
        assert!(levels(&out)[4] > -25.0);
    }

    #[test]
    fn what_is_no_sound_does_not_break_it() {
        let mut deep = deep();
        filtered(
            &mut deep,
            &[f32::NAN, f32::INFINITY, 1e30, -1e30].repeat(5 * PIECE),
        );
        let out = filtered(&mut deep, &syllables(0.2, 100 * PIECE));
        assert!(out.iter().all(|sample| sample.is_finite()));
        assert!(levels(&out)[9] > -25.0);
    }

    #[test]
    fn another_file_is_refused() {
        let longer = [MODEL, &[0, 0]].concat();
        for other in [&[][..], &MODEL[..1000], &longer] {
            assert_eq!(Deep::new(other).err(), Some(Unreadable));
        }
    }
}
