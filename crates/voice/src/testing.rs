//! Sounds to test with.

use std::f32::consts::TAU;

/// Tones of these frequencies and amplitudes, added.
#[expect(clippy::cast_precision_loss, reason = "short enough for 32 bits")]
#[must_use]
pub fn tones(parts: &[(f32, f32)], count: usize) -> Vec<f32> {
    (0..count)
        .map(|index| {
            let time = index as f32 / 48_000.0;
            parts
                .iter()
                .map(|(frequency, amplitude)| amplitude * (TAU * (frequency * time).fract()).sin())
                .sum()
        })
        .collect()
}

/// A tone of 440 Hz with this level in dBFS.
#[must_use]
pub fn tone_at(level: f32, count: usize) -> Vec<f32> {
    tones(
        &[(440.0, 2.0_f32.sqrt() * 10.0_f32.powf(level / 20.0))],
        count,
    )
}

/// Noise, the same every time, as loud as `amplitude` at most.
#[must_use]
pub fn noise(amplitude: f32, count: usize) -> Vec<f32> {
    let mut state = 0x2545_f491_u32;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            #[expect(clippy::cast_precision_loss, reason = "it is noise")]
            let share = state as f32 / u32::MAX as f32;
            amplitude * (2.0 * share - 1.0)
        })
        .collect()
}
