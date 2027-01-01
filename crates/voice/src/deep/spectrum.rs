//! From sound to frequencies and back, in windows of two pieces.

use std::{f64::consts::FRAC_PI_2, sync::Arc};

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};

use crate::PIECE;

const WINDOW: usize = 2 * PIECE;
/// How many frequencies a moment has, 50 Hz apart.
pub(super) const FREQUENCIES: usize = PIECE + 1;
/// What the network was trained with.
const LEVEL: f32 = 1.0 / 960.0;

pub(super) type Moment = [Complex32; FREQUENCIES];

pub(super) const SILENCE: Moment = [Complex32::ZERO; FREQUENCIES];

/// One direction of a stream of sound.
struct Side<T: ?Sized> {
    transform: Arc<T>,
    /// The half of a window that the next piece needs.
    half: [f32; PIECE],
    work: Box<[Complex32]>,
}

pub(super) struct Spectrum {
    there: Side<dyn RealToComplex<f32>>,
    back: Side<dyn ComplexToReal<f32>>,
    window: [f32; WINDOW],
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a window has 960 places, and a sine needs no more than 32 bits"
)]
fn window() -> [f32; WINDOW] {
    std::array::from_fn(|at| {
        let sine = (FRAC_PI_2 * (at as f64 + 0.5) / PIECE as f64).sin();
        (FRAC_PI_2 * sine * sine).sin() as f32
    })
}

impl Spectrum {
    pub(super) fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let there = planner.plan_fft_forward(WINDOW);
        let back = planner.plan_fft_inverse(WINDOW);
        Self {
            there: Side {
                work: there.make_scratch_vec().into(),
                transform: there,
                half: [0.0; PIECE],
            },
            back: Side {
                work: back.make_scratch_vec().into(),
                transform: back,
                half: [0.0; PIECE],
            },
            window: window(),
        }
    }

    /// The frequencies of this piece and the one before it.
    pub(super) fn there(&mut self, piece: &[f32; PIECE], moment: &mut Moment) {
        let mut sound = [0.0; WINDOW];
        let samples = self.there.half.iter().chain(piece);
        for ((sound, sample), window) in sound.iter_mut().zip(samples).zip(&self.window) {
            *sound = sample * window;
        }
        self.there.half = *piece;
        let Side {
            transform, work, ..
        } = &mut self.there;
        let done = transform.process_with_scratch(&mut sound, moment, work);
        debug_assert!(done.is_ok(), "all lengths are the ones of the plan");
        for frequency in moment {
            *frequency *= LEVEL;
        }
    }

    /// The piece before the newest one that these frequencies are of.
    pub(super) fn back(&mut self, moment: &mut Moment, piece: &mut [f32; PIECE]) {
        // A sound has nothing there, whatever a filter made of it.
        moment[0].im = 0.0;
        moment[PIECE].im = 0.0;
        let mut sound = [0.0; WINDOW];
        let Side {
            transform, work, ..
        } = &mut self.back;
        let done = transform.process_with_scratch(moment, &mut sound, work);
        debug_assert!(done.is_ok(), "all lengths are the ones of the plan");
        for (sample, window) in sound.iter_mut().zip(&self.window) {
            *sample *= window;
        }
        let (now, next) = sound.split_at(PIECE);
        for ((out, half), sample) in piece.iter_mut().zip(&self.back.half).zip(now) {
            *out = half + sample;
        }
        self.back.half.copy_from_slice(next);
    }

    pub(super) fn forget(&mut self) {
        self.there.half = [0.0; PIECE];
        self.back.half = [0.0; PIECE];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::noise;

    #[test]
    fn what_goes_there_comes_back_one_piece_later() {
        let sound = noise(0.3, 20 * PIECE);
        let mut spectrum = Spectrum::new();
        let mut moment = SILENCE;
        let mut out = Vec::new();
        for piece in sound.as_chunks::<PIECE>().0 {
            let mut back = [0.0; PIECE];
            spectrum.there(piece, &mut moment);
            spectrum.back(&mut moment, &mut back);
            out.extend_from_slice(&back);
        }
        for (out, sample) in out[PIECE..].iter().zip(&sound) {
            assert!((out - sample).abs() < 1e-5, "{out} {sample}");
        }
    }
}
