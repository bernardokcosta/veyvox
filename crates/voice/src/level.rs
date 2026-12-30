//! How loud something is.

/// The quietest level that is told. Silence is this loud, in dBFS.
pub const QUIETEST: f32 = -100.0;

/// The level above which somebody speaks, in dBFS, unless they chose another one.
pub const SPEAKING: f32 = -50.0;

/// The mean of the squares of samples in dBFS.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a level needs no more than 32 bits"
)]
#[must_use]
pub fn decibels(mean_square: f64) -> f32 {
    if mean_square > 0.0 {
        ((10.0 * mean_square.log10()) as f32).max(QUIETEST)
    } else {
        QUIETEST
    }
}

/// The mean of the squares of samples.
#[must_use]
pub fn mean_square(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }

    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    #[expect(clippy::cast_precision_loss, reason = "far fewer than 2^52 samples")]
    let count = samples.len() as f64;
    sum / count
}
