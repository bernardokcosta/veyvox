//! Fitting a choice to what the server allows. The choice itself is never changed: a
//! strict server must not decide about the next one.

use serde::{Deserialize, Serialize};
use veyvox_protocol::admin::{CameraLimits, CameraMode, Resolution, StreamingLimits};

/// What a capture is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturePlan {
    /// Width and height to fit into. `None` for as large as it is.
    pub size: Option<(u32, u32)>,
    /// Pictures per second.
    pub framerate: u32,
}

/// What holds until a server said what it allows.
#[must_use]
pub fn default_limits() -> StreamingLimits {
    StreamingLimits {
        max_bitrate_kbps: 20_000,
        min_bitrate_kbps: 500,
        bitrate_step_kbps: 500,
        allowed_resolutions: [540, 720, 1080].map(Resolution::Lines).to_vec(),
        allowed_framerates: vec![30, 45, 60],
        max_resolution: 1080,
        max_framerate: 60,
        bitrate_matrix_overrides: None,
        allow_custom_bitrate: true,
        camera: CameraLimits {
            mode: CameraMode::Fixed,
            default_resolution: 720,
            default_framerate: 30,
            default_bitrate_kbps: 2_000,
            allowed_resolutions: vec![540, 720, 1080],
            allowed_framerates: vec![30, 60],
            min_bitrate_kbps: 300,
            max_bitrate_kbps: 4_000,
            allow_custom_bitrate: true,
        },
    }
}

/// How wide a picture with so many lines is.
pub(super) const fn width_of(lines: i64) -> i64 {
    match lines {
        540 => 960,
        720 => 1_280,
        1440 => 2_560,
        2160 => 3_840,
        _ => 1_920,
    }
}

/// The value next to another one; the one itself if there is nothing to choose from.
pub(super) fn nearest(values: &[i64], to: i64) -> i64 {
    // The first of two that are as near.
    values
        .iter()
        .copied()
        .min_by_key(|value| value.abs_diff(to))
        .unwrap_or(to)
}

/// Fits it between two limits, the upper one of which counts more.
pub(super) fn within(value: i64, least: i64, most: i64) -> i64 {
    value.max(least).min(most)
}

/// A number of the server or of a person as one of WebRTC.
pub(super) fn count(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

pub(super) fn bits(kbps: i64) -> u32 {
    count(kbps.saturating_mul(1_000))
}
