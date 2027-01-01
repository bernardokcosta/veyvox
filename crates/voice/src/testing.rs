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

/// Something like somebody who says "a" four times a second: a voice for who looks at the
/// frequencies and how they come and go.
#[expect(clippy::cast_precision_loss, reason = "short enough for 32 bits")]
#[must_use]
pub fn syllables(amplitude: f32, count: usize) -> Vec<f32> {
    /// The pitch goes up and down, and there are harmonics up to 4 kHz.
    const PITCH: f32 = 130.0;
    const HARMONICS: u8 = 30;
    /// Where the vowel is strong, in Hz, and how much.
    const FORMANTS: [(f32, f32); 3] = [(750.0, 1.0), (1200.0, 0.6), (2600.0, 0.25)];
    let mut phase = 0.0_f32;
    (0..count)
        .map(|index| {
            let time = index as f32 / 48_000.0;
            let pitch = PITCH + 15.0 * (TAU * 0.7 * time).sin();
            phase = (phase + pitch / 48_000.0).fract();
            let sum: f32 = (1..=HARMONICS)
                .map(|harmonic| {
                    let harmonic = f32::from(harmonic);
                    let strength: f32 = FORMANTS
                        .iter()
                        .map(|(at, strength)| {
                            let far = (harmonic * pitch - at) / 130.0;
                            strength / (1.0 + far * far)
                        })
                        .sum();
                    strength * (TAU * (phase * harmonic).fract()).sin()
                })
                .sum();
            let loud = (TAU * 2.0 * time).sin().powi(2);
            amplitude * loud * sum
        })
        .collect()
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
