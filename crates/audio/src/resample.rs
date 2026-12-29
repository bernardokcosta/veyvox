//! Changes how many samples a second has.

use std::f64::consts::PI;

/// A whole sound with two channels at [`RATE`](crate::RATE), whatever it was before.
#[must_use]
pub fn at_our_rate(frames: Vec<[f32; 2]>, rate: u32) -> Vec<[f32; 2]> {
    if rate == crate::RATE || rate == 0 {
        return frames;
    }
    let mut resampler = Resampler::new(rate, crate::RATE);
    let silence = std::iter::repeat_n([0.0; 2], resampler.delay());
    let mut early = resampler.delay() as u64 * u64::from(crate::RATE) / u64::from(rate);
    let mut result = Vec::new();
    for frame in frames.into_iter().chain(silence) {
        resampler.push(frame);
        while let Some(frame) = resampler.take() {
            // What comes before the sound is the way through the filter.
            if early > 0 {
                early -= 1;
            } else {
                result.push(frame);
            }
        }
    }
    result
}

/// How many samples on each side a new one is made of, at the lower of the two rates.
const REACH: usize = 32;
/// Where the filter begins, as a share of what the lower rate can carry. The rest of the way
/// is what a filter of this length needs to become steep.
const EDGE: f64 = 0.91;
/// How far down the filter pushes what would come back as another tone: about 90 dB.
const SHAPE: f64 = 9.0;

/// Turns frames of one rate into frames of another, `C` samples each.
///
/// Each new sample is a sum over the old ones around it, weighed with a windowed sinc. The
/// weights are computed once: the rates of devices have few places a new sample can be
/// between two old ones. Nothing is allocated afterwards.
#[derive(Debug, Clone)]
pub(crate) struct Resampler<const C: usize> {
    /// The weights for each place, one after another.
    weights: Vec<f32>,
    /// The last frames, twice, so that they can always be read in one piece.
    recent: Vec<[f32; C]>,
    length: usize,
    oldest: usize,
    /// Places between two old samples, and how many of them a new one is further.
    places: usize,
    step: usize,
    /// Where the next new sample is, in places after the middle of the recent ones.
    next: usize,
}

impl<const C: usize> Resampler<C> {
    pub(crate) fn new(from: u32, to: u32) -> Self {
        let common = greatest_common(from, to);
        let (places, step) = ((to / common) as usize, (from / common) as usize);
        // Fewer samples per second: the filter has to be longer, or tones come back.
        let reach = (REACH * step.max(places)).div_ceil(places);
        let length = 2 * reach;
        Self {
            weights: weights(places, reach, f64::from(to.min(from)) / f64::from(from)),
            recent: vec![[0.0; C]; 2 * length],
            length,
            oldest: 0,
            places,
            step,
            next: 0,
        }
    }

    /// How many old frames it takes until a frame comes out again.
    pub(crate) fn delay(&self) -> usize {
        self.length / 2
    }

    /// Takes a frame. Then [`take`](Self::take) gives none, one or more.
    pub(crate) fn push(&mut self, frame: [f32; C]) {
        self.recent[self.oldest] = frame;
        self.recent[self.oldest + self.length] = frame;
        self.oldest = (self.oldest + 1) % self.length;
        self.next = self.next.saturating_sub(self.places);
    }

    /// Gives the next frame, if it can already be known.
    pub(crate) fn take(&mut self) -> Option<[f32; C]> {
        if self.next >= self.places {
            return None;
        }

        let weights = &self.weights[self.next * self.length..][..self.length];
        let recent = &self.recent[self.oldest..][..self.length];
        let mut sum = [0.0; C];
        for (frame, weight) in recent.iter().zip(weights) {
            for (sum, sample) in sum.iter_mut().zip(frame) {
                *sum += sample * weight;
            }
        }
        self.next += self.step;
        Some(sum)
    }
}

const fn greatest_common(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { greatest_common(b, a % b) }
}

/// The weights of `2 * reach` old samples for each place. `share` is the lower rate as a
/// share of the old one.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "small whole numbers, and weights below 1"
)]
fn weights(places: usize, reach: usize, share: f64) -> Vec<f32> {
    let cutoff = EDGE * share;
    let mut all = Vec::with_capacity(places * 2 * reach);
    for place in 0..places {
        let place = place as f64 / places as f64;
        let row: Vec<f64> = (0..2 * reach)
            .map(|index| {
                // How far the old sample is from the new one.
                let distance = index as f64 + 1.0 - reach as f64 - place;
                sinc(cutoff * distance) * window(distance / reach as f64)
            })
            .collect();
        // Silence between tones would hum if the places were not equally loud.
        let sum: f64 = row.iter().sum();
        all.extend(row.iter().map(|weight| (weight / sum) as f32));
    }
    all
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// The window of Kaiser, from −1 to 1.
fn window(x: f64) -> f64 {
    let inside = 1.0 - x * x;
    if inside <= 0.0 {
        0.0
    } else {
        bessel(SHAPE * inside.sqrt()) / bessel(SHAPE)
    }
}

/// The modified Bessel function of the first kind, of order 0.
fn bessel(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut k = 1.0;
    while term > sum * 1e-12 {
        term *= quarter / (k * k);
        sum += term;
        k += 1.0;
    }
    sum
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn a_whole_sound_keeps_its_length_and_its_beginning() {
        let frames: Vec<_> = (0..44_100)
            .map(|index| [if index < 22_050 { 0.0 } else { 0.5 }; 2])
            .collect();

        let result = at_our_rate(frames.clone(), 44_100);

        assert!(result.len().abs_diff(48_000) <= 2, "{}", result.len());
        assert!(result[23_900][0].abs() < 0.1 && result[24_100][0] > 0.4);
        assert_eq!(at_our_rate(frames.clone(), crate::RATE), frames);
    }
    use veyvox_voice::{decibels, mean_square};

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "short sounds"
    )]
    fn tone(frequency: f64, rate: u32, count: usize, delay: f64) -> Vec<f32> {
        (0..count)
            .map(|index| {
                let time = index as f64 / f64::from(rate) - delay;
                (0.5 * (2.0 * PI * frequency * time).sin()) as f32
            })
            .collect()
    }

    fn resample(from: u32, to: u32, sound: &[f32]) -> Vec<f32> {
        let mut resampler = Resampler::<1>::new(from, to);
        let mut out = Vec::new();
        for &sample in sound {
            resampler.push([sample]);
            while let Some([sample]) = resampler.take() {
                out.push(sample);
            }
        }
        out
    }

    #[rstest]
    #[case::of_a_disc(44_100, 48_000)]
    #[case::to_a_disc(48_000, 44_100)]
    #[case::of_a_telephone(8000, 48_000)]
    #[case::of_a_headset(16_000, 48_000)]
    #[case::of_a_studio(96_000, 48_000)]
    #[case::to_a_studio(48_000, 192_000)]
    fn a_tone_stays_the_same(#[case] from: u32, #[case] to: u32) {
        let count = from as usize;
        let out = resample(from, to, &tone(1000.0, from, count, 0.0));
        #[expect(clippy::cast_precision_loss, reason = "a small number")]
        let delay = Resampler::<1>::new(from, to).delay() as f64 / f64::from(from);
        let perfect = tone(1000.0, to, out.len(), delay);

        assert!(out.len().abs_diff(to as usize) <= 1 + to as usize / from as usize);
        // Not its beginning, where the filter still remembers the silence.
        let quiet = out.len() / 10;
        let wrong: Vec<f32> = out[quiet..]
            .iter()
            .zip(&perfect[quiet..])
            .map(|(a, b)| a - b)
            .collect();
        let error = decibels(mean_square(&wrong));
        assert!(error < -85.0, "{error} dB");
    }

    #[rstest]
    #[case::to_a_disc(48_000, 44_100, 23_500.0)]
    #[case::of_a_studio(96_000, 48_000, 30_000.0)]
    #[case::of_a_large_studio(192_000, 48_000, 60_000.0)]
    fn what_the_lower_rate_cannot_carry_does_not_come_back(
        #[case] from: u32,
        #[case] to: u32,
        #[case] frequency: f64,
    ) {
        let out = resample(from, to, &tone(frequency, from, from as usize, 0.0));
        let left = decibels(mean_square(&out[1000..]));

        assert!(left < -70.0, "{left} dB");
    }

    #[test]
    fn everything_a_voice_has_is_kept() {
        let out = resample(44_100, 48_000, &tone(18_000.0, 44_100, 44_100, 0.0));
        let level = decibels(mean_square(&out[1000..]));

        // A tone of half the scale has −9 dB.
        assert!((level + 9.03).abs() < 0.1, "{level} dB");
    }

    #[test]
    fn channels_do_not_mix() {
        let mut resampler = Resampler::<2>::new(44_100, 48_000);
        for _ in 0..1000 {
            resampler.push([0.5, -0.25]);
            while resampler.take().is_some() {}
        }
        resampler.push([0.5, -0.25]);

        let [left, right] = resampler.take().unwrap();
        assert!((left - 0.5).abs() < 1e-3 && (right + 0.25).abs() < 1e-3);
    }
}
