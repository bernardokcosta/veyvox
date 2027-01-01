//! `DeepFilterNet3`: an encoder that gets to know the sound, a decoder that says how much of
//! every band is a voice, and one that says how to filter the lower frequencies.
//!
//! H. Schröter, T. Rosenkranz, A. N. Escalante-B., A. Maier: "`DeepFilterNet`: Perceptually
//! Motivated Real-Time Speech Enhancement", 2023.

use super::{
    Unreadable,
    layers::{
        Groups, HELD, Memory, Mix, Near, Patch, Recent, Scale, Spread, Weights, rectify, sigmoid,
        tanh,
    },
};

/// The bands for which it says how much is a voice.
pub(super) const BANDS: usize = 32;
/// The lowest frequencies, which it filters one by one.
pub(super) const FINE: usize = 96;
/// How many moments the filter of a frequency goes over.
pub(super) const TAPS: usize = 5;

const CHANNELS: usize = 64;
/// What the encoder knows of a moment.
const KNOWN: usize = 512;
/// A filter has two values for every moment, a complex number.
const FILTER: usize = 2 * TAPS;
/// How clear the voice can be at least and above that, in dB.
const LEAST_CLEAR: f32 = -15.0;
const CLEARER: f32 = 50.0;

/// What the encoder gives to the decoders.
pub(super) struct Encoder {
    look: Patch,
    halve: (Near<2>, Mix),
    halve_again: (Near<2>, Mix),
    refine: (Near<1>, Mix),
    look_fine: (Patch, Mix),
    halve_fine: (Near<2>, Mix),
    from_fine: Groups,
    into: Groups,
    memory: Memory,
    out_of: Groups,
    clear: Box<[f32]>,
    biases: Box<[f32]>,
    /// What comes out, for the decoders.
    wide: Box<[f32]>,
    half: Box<[f32]>,
    quarter: Box<[f32]>,
    refined: Box<[f32]>,
    fine: Box<[f32]>,
    known: [f32; KNOWN],
    scratch: Box<[f32]>,
}

fn room(width: usize) -> Box<[f32]> {
    vec![0.0; CHANNELS * width].into_boxed_slice()
}

impl Encoder {
    fn read(from: &mut Weights<'_>) -> Result<Self, Unreadable> {
        let mix = |from: &mut Weights<'_>| Mix::read(from, CHANNELS, CHANNELS);
        Ok(Self {
            look: Patch::read(from, CHANNELS, 1, BANDS)?,
            biases: from.take(CHANNELS)?,
            halve: (Near::read(from, CHANNELS)?, mix(from)?),
            halve_again: (Near::read(from, CHANNELS)?, mix(from)?),
            refine: (Near::read(from, CHANNELS)?, mix(from)?),
            look_fine: (Patch::read(from, CHANNELS, 2, FINE)?, mix(from)?),
            halve_fine: (Near::read(from, CHANNELS)?, mix(from)?),
            from_fine: Groups::read(from, 32, 96, 16)?,
            into: Groups::read(from, 16, 32, 16)?,
            memory: Memory::read(from)?,
            out_of: Groups::read(from, 16, 16, 32)?,
            clear: from.take(KNOWN + 1)?,
            wide: room(BANDS),
            half: room(BANDS / 2),
            quarter: room(BANDS / 4),
            refined: room(BANDS / 4),
            fine: room(FINE),
            known: [0.0; KNOWN],
            scratch: room(FINE),
        })
    }

    /// Hears a moment, and says how much louder a voice is than the rest, in dB.
    pub(super) fn run(&mut self, bands: &[f32; BANDS], fine: &[f32; 2 * FINE]) -> f32 {
        self.look.run(bands, &mut self.wide);
        for (channel, bias) in self
            .wide
            .as_chunks_mut::<BANDS>()
            .0
            .iter_mut()
            .zip(&self.biases)
        {
            for value in channel {
                *value = (*value + bias).max(0.0);
            }
        }
        let near = &mut self.scratch[..CHANNELS * BANDS / 2];
        self.halve.0.run(&self.wide, near);
        self.halve.1.run(near, &mut self.half);
        let near = &mut self.scratch[..CHANNELS * BANDS / 4];
        self.halve_again.0.run(&self.half, near);
        self.halve_again.1.run(near, &mut self.quarter);
        self.refine.0.run(&self.quarter, near);
        self.refine.1.run(near, &mut self.refined);

        self.look_fine.0.run(fine, &mut self.scratch);
        self.look_fine.1.run(&self.scratch, &mut self.fine);
        let mut halved = [0.0; CHANNELS * FINE / 2];
        let near = &mut self.scratch[..CHANNELS * FINE / 2];
        self.halve_fine.0.run(&self.fine, near);
        self.halve_fine.1.run(near, &mut halved);

        let turned = &mut self.scratch[..CHANNELS * FINE / 2];
        turn(&halved, turned, CHANNELS);
        let mut sum = [0.0; KNOWN];
        self.from_fine.run(turned, &mut sum);
        rectify(&mut sum);
        for (channel, values) in self
            .refined
            .as_chunks::<{ BANDS / 4 }>()
            .0
            .iter()
            .enumerate()
        {
            for (band, value) in values.iter().enumerate() {
                sum[band * CHANNELS + channel] += value;
            }
        }

        let mut few = [0.0; HELD];
        self.into.run(&sum, &mut few);
        rectify(&mut few);
        self.out_of.run(self.memory.run(&few), &mut self.known);
        rectify(&mut self.known);

        let weights = self.clear.iter();
        let one = std::iter::once(&1.0);
        let clear: f32 = weights
            .zip(self.known.iter().chain(one))
            .map(|(weight, value)| weight * value)
            .sum();
        CLEARER.mul_add(sigmoid(clear), LEAST_CLEAR)
    }

    fn forget(&mut self) {
        self.look.forget();
        self.look_fine.0.forget();
        self.memory.forget();
    }
}

/// From channel after channel to band after band.
fn turn(channels: &[f32], bands: &mut [f32], count: usize) {
    let width = channels.len() / count;
    for (channel, values) in channels.chunks_exact(width).enumerate() {
        for (band, value) in bands.chunks_exact_mut(count).zip(values) {
            band[channel] = *value;
        }
    }
}

/// Says how much of every band is a voice, from 0 to 1.
struct Shares {
    into: Groups,
    memories: [Memory; 2],
    out_of: Groups,
    of_refined: Scale,
    refine: (Near<1>, Mix),
    of_quarter: Scale,
    double: (Spread, Mix),
    of_half: Scale,
    double_again: (Spread, Mix),
    of_wide: Scale,
    last: Near<1>,
    bias: f32,
}

impl Shares {
    fn read(from: &mut Weights<'_>) -> Result<Self, Unreadable> {
        let mix = |from: &mut Weights<'_>| Mix::read(from, CHANNELS, CHANNELS);
        Ok(Self {
            into: Groups::read(from, 16, 32, 16)?,
            memories: [Memory::read(from)?, Memory::read(from)?],
            out_of: Groups::read(from, 16, 16, 32)?,
            of_refined: Scale::read(from, CHANNELS)?,
            refine: (Near::read(from, CHANNELS)?, mix(from)?),
            of_quarter: Scale::read(from, CHANNELS)?,
            double: (Spread::read(from, CHANNELS)?, mix(from)?),
            of_half: Scale::read(from, CHANNELS)?,
            double_again: (Spread::read(from, CHANNELS)?, mix(from)?),
            of_wide: Scale::read(from, CHANNELS)?,
            last: Near::read(from, CHANNELS)?,
            bias: from.take(1)?[0],
        })
    }

    fn run(&mut self, heard: &Encoder) -> [f32; BANDS] {
        let mut few = [0.0; HELD];
        self.into.run(&heard.known, &mut few);
        rectify(&mut few);
        let [first, second] = &mut self.memories;
        let mut many = [0.0; KNOWN];
        self.out_of.run(second.run(first.run(&few)), &mut many);
        rectify(&mut many);

        let mut small = [0.0; CHANNELS * BANDS / 4];
        let mut near = [0.0; CHANNELS * BANDS];
        turn(&many, &mut small, BANDS / 4);
        self.of_refined.add(&heard.refined, &mut small);
        let of_small = &mut near[..CHANNELS * BANDS / 4];
        self.refine.0.run(&small, of_small);
        self.refine.1.run(of_small, &mut small);

        self.of_quarter.add(&heard.quarter, &mut small);
        let mut middle = [0.0; CHANNELS * BANDS / 2];
        let of_middle = &mut near[..CHANNELS * BANDS / 2];
        self.double.0.run(&small, of_middle);
        self.double.1.run(of_middle, &mut middle);

        self.of_half.add(&heard.half, &mut middle);
        let mut large = [0.0; CHANNELS * BANDS];
        self.double_again.0.run(&middle, &mut near);
        self.double_again.1.run(&near, &mut large);

        self.of_wide.add(&heard.wide, &mut large);
        self.last.run(&large, &mut near);
        let mut shares = [self.bias; BANDS];
        for channel in near.as_chunks::<BANDS>().0 {
            for (share, value) in shares.iter_mut().zip(channel) {
                *share += value;
            }
        }
        shares.map(sigmoid)
    }
}

/// Says how to filter the lowest frequencies.
struct Filters {
    into: Groups,
    memories: [Memory; 2],
    past_it: Groups,
    recent: (Recent, Mix),
    out_of: Groups,
}

impl Filters {
    fn read(from: &mut Weights<'_>) -> Result<Self, Unreadable> {
        Ok(Self {
            into: Groups::read(from, 8, 64, 32)?,
            memories: [Memory::read(from)?, Memory::read(from)?],
            past_it: Groups::read(from, 16, 32, 16)?,
            recent: (
                Recent::read(from, CHANNELS, FILTER, FINE)?,
                Mix::read(from, FILTER, FILTER)?,
            ),
            out_of: Groups::read(from, 16, 16, 60)?,
        })
    }

    fn run(&mut self, heard: &Encoder) -> [[f32; FILTER]; FINE] {
        let mut few = [0.0; HELD];
        self.into.run(&heard.known, &mut few);
        rectify(&mut few);
        let [first, second] = &mut self.memories;
        let mut sum = *second.run(first.run(&few));
        self.past_it.add(&heard.known, &mut sum);

        let mut filters = [[0.0; FILTER]; FINE];
        self.out_of.run(&sum, filters.as_flattened_mut());
        let mut recent = [0.0; FILTER * FINE];
        let mut mixed = [0.0; FILTER * FINE];
        self.recent.0.run(&heard.fine, &mut recent);
        self.recent.1.run(&recent, &mut mixed);
        for (frequency, filter) in filters.iter_mut().enumerate() {
            for (value, channel) in filter.iter_mut().zip(mixed.as_chunks::<FINE>().0) {
                *value = tanh(*value) + channel[frequency];
            }
        }
        filters
    }
}

/// What it says of a moment.
pub(super) struct Said {
    /// How much of every band is a voice, from 0 to 1.
    pub(super) shares: [f32; BANDS],
    /// For each of the lowest frequencies a complex number for every moment, from the oldest on.
    pub(super) filters: [[f32; FILTER]; FINE],
}

pub(super) struct Network {
    encoder: Encoder,
    shares: Shares,
    filters: Filters,
}

impl Network {
    pub(super) fn read(model: &[u8]) -> Result<Self, Unreadable> {
        let from = &mut Weights(model);
        let network = Self {
            encoder: Encoder::read(from)?,
            shares: Shares::read(from)?,
            filters: Filters::read(from)?,
        };
        if from.0.is_empty() {
            Ok(network)
        } else {
            Err(Unreadable)
        }
    }

    /// Hears a moment, and says how much louder a voice is than the rest, in dB.
    pub(super) fn hear(&mut self, bands: &[f32; BANDS], fine: &[f32; 2 * FINE]) -> f32 {
        self.encoder.run(bands, fine)
    }

    /// What to do with the moment that it heard.
    pub(super) fn say(&mut self) -> Said {
        Said {
            shares: self.shares.run(&self.encoder),
            filters: self.filters.run(&self.encoder),
        }
    }

    /// It is as if it had heard nothing yet.
    pub(super) fn forget(&mut self) {
        self.encoder.forget();
        self.filters.recent.0.forget();
        for memory in self
            .shares
            .memories
            .iter_mut()
            .chain(&mut self.filters.memories)
        {
            memory.forget();
        }
    }
}
