//! What the network is made of. Values lie channel after channel, and all sums go through
//! [`add_weighted`], which a compiler turns into vectors by itself.

use std::collections::VecDeque;

use super::Unreadable;

/// What the layers with a memory hold.
pub(super) const HELD: usize = 256;
/// An update, a reset and a new value for each.
const GATES: usize = 3 * HELD;

/// No number of 16 bits is as large.
const TOO_LARGE: f32 = 65_536.0;

/// The weights of a file, from the first to the last.
pub(super) struct Weights<'a>(pub(super) &'a [u8]);

impl Weights<'_> {
    pub(super) fn take(&mut self, count: usize) -> Result<Box<[f32]>, Unreadable> {
        let (taken, left) = self.0.split_at_checked(2 * count).ok_or(Unreadable)?;
        self.0 = left;
        let weights: Box<[f32]> = taken
            .as_chunks::<2>()
            .0
            .iter()
            .map(|bytes| from_half(u16::from_le_bytes(*bytes)))
            .collect();
        if weights.iter().all(|weight| weight.abs() < TOO_LARGE) {
            Ok(weights)
        } else {
            Err(Unreadable)
        }
    }
}

/// A number of 16 bits (binary16) as one of 32. What is none becomes [`TOO_LARGE`] or more.
fn from_half(bits: u16) -> f32 {
    /// The exponents of both begin at other values: this is 2^112.
    const SCALE: f32 = f32::from_bits((127 + 112) << 23);
    let size = f32::from_bits(u32::from(bits & 0x7fff) << 13) * SCALE;
    f32::from_bits(size.to_bits() | u32::from(bits & 0x8000) << 16)
}

/// How many rows are added at once: the sums are read and written so much less often.
const AT_ONCE: usize = 8;

/// Adds rows as long as `sums`, each times its weight.
fn add_weighted(sums: &mut [f32], rows: &[f32], weights: &[f32]) {
    let width = sums.len();
    let (many, few) = weights.as_chunks::<AT_ONCE>();
    let (rows, rest) = rows.split_at(AT_ONCE * width * many.len());
    for (rows, weights) in rows.chunks_exact(AT_ONCE * width).zip(many) {
        add_rows(sums, rows, weights);
    }
    for (row, weight) in rest.chunks_exact(width).zip(few) {
        for (sum, value) in sums.iter_mut().zip(row) {
            *sum += weight * value;
        }
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "so a compiler sees that it can do several at once, and a person the sum"
)]
fn add_rows(sums: &mut [f32], rows: &[f32], weights: &[f32; AT_ONCE]) {
    let width = sums.len();
    let mut rows = rows.chunks_exact(width);
    let rows: [&[f32]; AT_ONCE] = std::array::from_fn(|_| rows.next().unwrap_or_default());
    let [r0, r1, r2, r3, r4, r5, r6, r7] = rows.map(|row| &row[..width]);
    let [a, b, c, d, e, f, g, h] = *weights;
    for at in 0..width {
        sums[at] += a * r0[at]
            + b * r1[at]
            + c * r2[at]
            + d * r3[at]
            + e * r4[at]
            + f * r5[at]
            + g * r6[at]
            + h * r7[at];
    }
}

pub(super) fn rectify(values: &mut [f32]) {
    for value in values {
        *value = value.max(0.0);
    }
}

/// The hyperbolic tangent, to seven digits. Unlike the exact one a compiler can do several at
/// once. The numbers are those of Eigen.
pub(super) fn tanh(value: f32) -> f32 {
    /// From here on it is one.
    const MOST: f32 = 7.905_311_6;
    const ABOVE: [f32; 7] = [
        -2.760_768_5e-16,
        2.000_188e-13,
        -8.604_672e-11,
        5.122_297e-8,
        1.485_722_4e-5,
        6.372_619_3e-4,
        4.893_524_6e-3,
    ];
    const BELOW: [f32; 4] = [1.198_258_4e-6, 1.185_347_1e-4, 2.268_434_6e-3, 4.893_525e-3];
    let value = if value > MOST { MOST } else { value };
    let value = if value < -MOST { -MOST } else { value };
    let square = value * value;
    let sum = |factors: &[f32]| {
        factors
            .iter()
            .fold(0.0, |sum, factor| sum * square + factor)
    };
    value * sum(&ABOVE) / sum(&BELOW)
}

pub(super) fn sigmoid(value: f32) -> f32 {
    0.5 + 0.5 * tanh(0.5 * value)
}

/// Makes channels out of channels, without a look at the bands beside.
pub(super) struct Mix {
    weights: Box<[f32]>,
    biases: Box<[f32]>,
}

impl Mix {
    pub(super) fn read(
        from: &mut Weights<'_>,
        inputs: usize,
        outputs: usize,
    ) -> Result<Self, Unreadable> {
        Ok(Self {
            weights: from.take(inputs * outputs)?,
            biases: from.take(outputs)?,
        })
    }

    pub(super) fn run(&self, input: &[f32], output: &mut [f32]) {
        let width = output.len() / self.biases.len();
        let inputs = self.weights.len() / self.biases.len();
        let channels = output.chunks_exact_mut(width);
        for ((sums, weights), bias) in channels
            .zip(self.weights.chunks_exact(inputs))
            .zip(&self.biases)
        {
            sums.fill(*bias);
            add_weighted(sums, input, weights);
        }
        rectify(output);
    }
}

/// Mixes every band with the two beside it, and keeps one of `STEP`.
pub(super) struct Near<const STEP: usize>(Box<[f32]>);

impl<const STEP: usize> Near<STEP> {
    pub(super) fn read(from: &mut Weights<'_>, channels: usize) -> Result<Self, Unreadable> {
        Ok(Self(from.take(3 * channels)?))
    }

    pub(super) fn run(&self, input: &[f32], output: &mut [f32]) {
        let (weights, _) = self.0.as_chunks::<3>();
        let width = input.len() / weights.len();
        let channels = input
            .chunks_exact(width)
            .zip(output.chunks_exact_mut(width / STEP));
        for ((input, output), [before, same, after]) in channels.zip(weights) {
            for (at, out) in output.iter_mut().enumerate() {
                let at = at * STEP;
                let beside = |at: usize| input.get(at).copied().unwrap_or_default();
                *out =
                    before * beside(at.wrapping_sub(1)) + same * input[at] + after * beside(at + 1);
            }
        }
    }
}

/// The reverse of [`Near`] with a step of two: makes two bands out of each.
pub(super) struct Spread(Box<[f32]>);

impl Spread {
    pub(super) fn read(from: &mut Weights<'_>, channels: usize) -> Result<Self, Unreadable> {
        Ok(Self(from.take(3 * channels)?))
    }

    pub(super) fn run(&self, input: &[f32], output: &mut [f32]) {
        let (weights, _) = self.0.as_chunks::<3>();
        let width = input.len() / weights.len();
        let channels = input
            .chunks_exact(width)
            .zip(output.chunks_exact_mut(2 * width));
        for ((input, output), [before, same, after]) in channels.zip(weights) {
            let pairs = output.as_chunks_mut::<2>().0.iter_mut();
            for (at, ([even, odd], value)) in pairs.zip(input).enumerate() {
                let next = input.get(at + 1).copied().unwrap_or_default();
                *even = same * value;
                *odd = after * value + before * next;
            }
        }
    }
}

/// Makes every channel larger or smaller.
pub(super) struct Scale {
    factors: Box<[f32]>,
    biases: Box<[f32]>,
}

impl Scale {
    pub(super) fn read(from: &mut Weights<'_>, channels: usize) -> Result<Self, Unreadable> {
        Ok(Self {
            factors: from.take(channels)?,
            biases: from.take(channels)?,
        })
    }

    /// Adds what comes out.
    pub(super) fn add(&self, input: &[f32], sums: &mut [f32]) {
        let width = input.len() / self.factors.len();
        let channels = input.chunks_exact(width).zip(sums.chunks_exact_mut(width));
        for (((input, sums), factor), bias) in channels.zip(&self.factors).zip(&self.biases) {
            for (sum, value) in sums.iter_mut().zip(input) {
                *sum += (factor * value + bias).max(0.0);
            }
        }
    }
}

/// Connects values with values, each group of them for itself.
pub(super) struct Groups {
    weights: Box<[f32]>,
    groups: usize,
}

impl Groups {
    pub(super) fn read(
        from: &mut Weights<'_>,
        groups: usize,
        inputs: usize,
        outputs: usize,
    ) -> Result<Self, Unreadable> {
        Ok(Self {
            weights: from.take(groups * inputs * outputs)?,
            groups,
        })
    }

    pub(super) fn run(&self, input: &[f32], output: &mut [f32]) {
        output.fill(0.0);
        self.add(input, output);
    }

    pub(super) fn add(&self, input: &[f32], sums: &mut [f32]) {
        let groups = input
            .chunks_exact(input.len() / self.groups)
            .zip(sums.chunks_exact_mut(sums.len() / self.groups));
        let weights = self.weights.chunks_exact(self.weights.len() / self.groups);
        for ((input, sums), weights) in groups.zip(weights) {
            add_weighted(sums, weights, input);
        }
    }
}

/// Remembers what was, and decides what of it stays (a gated recurrent unit).
pub(super) struct Memory {
    of_input: Box<[f32]>,
    of_held: Box<[f32]>,
    biases: Box<[f32]>,
    held: [f32; HELD],
}

impl Memory {
    pub(super) fn read(from: &mut Weights<'_>) -> Result<Self, Unreadable> {
        Ok(Self {
            of_input: from.take(HELD * GATES)?,
            of_held: from.take(HELD * GATES)?,
            biases: from.take(2 * GATES)?,
            held: [0.0; HELD],
        })
    }

    pub(super) fn run(&mut self, input: &[f32]) -> &[f32; HELD] {
        let mut new = [0.0; GATES];
        let mut old = [0.0; GATES];
        let (of_new, of_old) = self.biases.split_at(GATES);
        new.copy_from_slice(of_new);
        old.copy_from_slice(of_old);
        add_weighted(&mut new, &self.of_input, input);
        add_weighted(&mut old, &self.of_held, &self.held);

        let gates = new.as_chunks::<HELD>().0.iter();
        let mut gates = gates.zip(old.as_chunks::<HELD>().0);
        let (Some(update), Some(reset), Some(value)) = (gates.next(), gates.next(), gates.next())
        else {
            return &self.held;
        };
        for (at, held) in self.held.iter_mut().enumerate() {
            let stays = sigmoid(update.0[at] + update.1[at]);
            let counts = sigmoid(reset.0[at] + reset.1[at]);
            let fresh = tanh(value.0[at] + counts * value.1[at]);
            *held = fresh + stays * (*held - fresh);
        }
        &self.held
    }

    pub(super) fn forget(&mut self) {
        self.held = [0.0; HELD];
    }
}

/// Looks at the bands beside, now and at the two moments before. Some channels see one input,
/// and as many the next.
pub(super) struct Patch {
    weights: Box<[f32]>,
    channels: usize,
    /// What came, from the oldest on, with a zero on both sides of each input.
    past: VecDeque<Box<[f32]>>,
}

impl Patch {
    const TIMES: usize = 3;

    pub(super) fn read(
        from: &mut Weights<'_>,
        channels: usize,
        inputs: usize,
        width: usize,
    ) -> Result<Self, Unreadable> {
        let empty = || vec![0.0; inputs * (width + 2)].into_boxed_slice();
        Ok(Self {
            weights: from.take(channels * 3 * Self::TIMES)?,
            channels: channels / inputs,
            past: std::iter::repeat_with(empty).take(Self::TIMES).collect(),
        })
    }

    pub(super) fn run(&mut self, input: &[f32], output: &mut [f32]) {
        let width = output.len() * 3 * Self::TIMES / self.weights.len();
        self.past.rotate_left(1);
        if let Some(newest) = self.past.back_mut() {
            let rows = newest.chunks_exact_mut(width + 2);
            for (row, input) in rows.zip(input.chunks_exact(width)) {
                row[1..=width].copy_from_slice(input);
            }
        }

        output.fill(0.0);
        let (weights, _) = self.weights.as_chunks::<{ 3 * Self::TIMES }>();
        for (channel, (sums, weights)) in output.chunks_exact_mut(width).zip(weights).enumerate() {
            let input = channel / self.channels * (width + 2);
            for (past, [before, same, after]) in self.past.iter().zip(weights.as_chunks().0) {
                let row = &past[input..input + width + 2];
                for (sum, near) in sums.iter_mut().zip(row.array_windows::<3>()) {
                    *sum += before * near[0] + same * near[1] + after * near[2];
                }
            }
        }
    }

    pub(super) fn forget(&mut self) {
        for past in &mut self.past {
            past.fill(0.0);
        }
    }
}

/// Mixes channels over the last moments, one half of them for each half of what comes out.
pub(super) struct Recent {
    /// For every output all channels of a moment, and that for every moment.
    weights: Box<[f32]>,
    outputs: usize,
    past: VecDeque<Box<[f32]>>,
}

impl Recent {
    const TIMES: usize = 5;

    pub(super) fn read(
        from: &mut Weights<'_>,
        channels: usize,
        outputs: usize,
        width: usize,
    ) -> Result<Self, Unreadable> {
        let seen = channels / 2;
        let read = from.take(outputs * seen * Self::TIMES)?;
        let weights = read
            .chunks_exact(seen * Self::TIMES)
            .flat_map(|read| {
                (0..Self::TIMES).flat_map(|time| read.iter().skip(time).step_by(Self::TIMES))
            })
            .copied()
            .collect();
        let empty = || vec![0.0; channels * width].into_boxed_slice();
        Ok(Self {
            weights,
            outputs,
            past: std::iter::repeat_with(empty).take(Self::TIMES).collect(),
        })
    }

    pub(super) fn run(&mut self, input: &[f32], output: &mut [f32]) {
        self.past.rotate_left(1);
        if let Some(newest) = self.past.back_mut() {
            newest.copy_from_slice(input);
        }
        output.fill(0.0);
        let width = output.len() / self.outputs;
        let weights = self.weights.chunks_exact(self.weights.len() / self.outputs);
        for (at, (sums, weights)) in output.chunks_exact_mut(width).zip(weights).enumerate() {
            let moments = weights.chunks_exact(weights.len() / Self::TIMES);
            for (past, weights) in self.past.iter().zip(moments) {
                let (first, second) = past.split_at(past.len() / 2);
                let seen = if at < self.outputs / 2 { first } else { second };
                add_weighted(sums, seen, weights);
            }
        }
    }

    pub(super) fn forget(&mut self) {
        for past in &mut self.past {
            past.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_halves() {
        let halves = [0x3c00_u16, 0xc000, 0x3555, 0x0001, 0x0000, 0x7bff];
        let bytes: Vec<u8> = halves.iter().flat_map(|half| half.to_le_bytes()).collect();
        let mut weights = Weights(&bytes);
        let read = weights.take(6).unwrap();
        assert_eq!(read[..2], [1.0, -2.0]);
        assert!((read[2] - 1.0 / 3.0).abs() < 1e-4);
        assert_eq!(read[3..], [2_f32.powi(-24), 0.0, 65504.0]);
        assert!(weights.take(1).is_err());
    }

    #[test]
    fn refuses_weights_that_are_no_numbers() {
        assert!(Weights(&0x7c00_u16.to_le_bytes()).take(1).is_err());
    }

    #[test]
    fn adds_rows_by_their_weight() {
        // Rows of 0, 1, 2, 3 and of 4, 5, 6, 7 and so on, more than are added at once.
        let rows: Vec<f32> = (0..40_u8).map(f32::from).collect();
        let mut weights = [0.0; 10];
        (weights[0], weights[2], weights[9]) = (1.0, 2.0, 10.0);
        let mut sums = [100.0, 200.0, 300.0, 400.0];
        add_weighted(&mut sums, &rows, &weights);
        assert_eq!(sums, [476.0, 589.0, 702.0, 815.0]);
    }

    #[test]
    fn the_quick_tangent_is_right() {
        for step in -2000_i16..=2000 {
            let value = f32::from(step) / 100.0;
            let (quick, right) = (tanh(value), value.tanh());
            assert!((quick - right).abs() < 1e-6, "{value}: {quick} {right}");
        }
        assert!((sigmoid(1.0) - 0.731_058_6).abs() < 1e-6);
    }

    #[test]
    fn spreads_what_was_brought_together() {
        let near = Near::<2>(Box::new([1.0, 10.0, 100.0]));
        let mut few = [0.0; 2];
        near.run(&[1.0, 2.0, 3.0, 4.0], &mut few);
        assert_eq!(few, [210.0, 2.0 + 30.0 + 400.0]);

        let spread = Spread(Box::new([1.0, 10.0, 100.0]));
        let mut many = [0.0; 4];
        spread.run(&[1.0, 2.0], &mut many);
        assert_eq!(many, [10.0, 100.0 + 2.0, 20.0, 200.0]);
    }
}
