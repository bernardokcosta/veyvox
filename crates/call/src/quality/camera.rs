//! How a camera is sent.

use serde::{Deserialize, Serialize};
use veyvox_protocol::admin::{CameraLimits, CameraMode};

use super::limits::{CapturePlan, bits, count, nearest, width_of, within};
use crate::engine::{Codec, Keep, Layer, Outgoing};

/// What a smaller copy may cost, by its longer side.
const COPY_BITRATES: [(u32, u32); 4] = [
    (320, 160_000),
    (480, 300_000),
    (640, 600_000),
    (960, 1_200_000),
];
/// A picture this small is not worth another copy.
const SMALLEST_FULL_SIDE: u32 = 480;
const TWO_COPIES_FROM_SIDE: u32 = 960;
/// The smallest copy is for tiles in a corner.
const SMALL_COPY_FRAMERATE: u32 = 20;
const SMALL_COPY_SCALE: u32 = 4;

/// The camera somebody wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CameraChoice {
    /// Its lines.
    pub height: i64,
    /// Pictures per second.
    pub fps: i64,
    /// `None` for the usual one.
    pub custom_bitrate_kbps: Option<i64>,
}

impl Default for CameraChoice {
    fn default() -> Self {
        Self {
            height: 720,
            fps: 30,
            custom_bitrate_kbps: None,
        }
    }
}

impl CameraChoice {
    /// What this server makes of it.
    #[must_use]
    pub fn fitted(self, limits: &CameraLimits) -> Self {
        if limits.mode == CameraMode::Fixed {
            return Self {
                height: limits.default_resolution,
                fps: limits.default_framerate,
                custom_bitrate_kbps: None,
            };
        }
        let bitrate = self
            .custom_bitrate_kbps
            .filter(|_| limits.allow_custom_bitrate);
        Self {
            height: nearest(&limits.allowed_resolutions, self.height),
            fps: nearest(&limits.allowed_framerates, self.fps),
            custom_bitrate_kbps: bitrate
                .map(|kbps| within(kbps, limits.min_bitrate_kbps, limits.max_bitrate_kbps)),
        }
    }
}

/// What the camera is asked for, and what its largest picture may cost.
#[must_use]
pub fn camera_plan(choice: CameraChoice, limits: &CameraLimits) -> (CapturePlan, Layer) {
    let fitted = choice.fitted(limits);
    let kbps = fitted
        .custom_bitrate_kbps
        .unwrap_or(limits.default_bitrate_kbps);
    let capture = CapturePlan {
        size: Some((count(width_of(fitted.height)), count(fitted.height))),
        framerate: count(fitted.fps),
    };
    let full = Layer {
        max_bitrate: bits(kbps),
        max_framerate: Some(count(fitted.fps)),
        scale_down_by: 1.0,
    };
    (capture, full)
}

/// A camera in up to three sizes, so that everybody gets the one they draw, and a weak
/// connection gets a smaller one instead of a frozen one. Always VP8: every client encodes
/// several sizes of it, without depending on what a video chip accepts.
///
/// Movement matters more than detail in a face: fewer pixels rather than fewer pictures.
#[must_use]
pub fn camera_outgoing((width, height): (u32, u32), full: Layer) -> Outgoing {
    let longest = width.max(height);
    let scales: &[u32] = if longest >= TWO_COPIES_FROM_SIDE {
        &[SMALL_COPY_SCALE, 2]
    } else if longest > SMALLEST_FULL_SIDE {
        &[2]
    } else {
        &[]
    };

    let mut layers = Vec::with_capacity(scales.len() + 1);
    let mut sizes = Vec::with_capacity(scales.len() + 1);
    for &scale in scales {
        let size = longest.div_ceil(scale);
        let largest_copy = COPY_BITRATES[COPY_BITRATES.len() - 1];
        let (_, bitrate) = COPY_BITRATES
            .into_iter()
            .find(|(largest, _)| size <= *largest)
            .unwrap_or(largest_copy);
        let framerate = full.max_framerate.map(|most| {
            if scale == SMALL_COPY_SCALE {
                most.min(SMALL_COPY_FRAMERATE)
            } else {
                most
            }
        });
        layers.push(Layer {
            // The person or the server may have set the full picture very low.
            max_bitrate: bitrate.min(full.max_bitrate / scale),
            max_framerate: framerate,
            scale_down_by: f64::from(scale),
        });
        sizes.push(size);
    }
    layers.push(full);
    sizes.push(longest);

    Outgoing {
        layers,
        sizes,
        codec: Some(Codec::Vp8),
        is_stereo: false,
        keep: Keep::Rate,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{super::default_limits, *};

    const FULL: Layer = Layer {
        max_bitrate: 2_000_000,
        max_framerate: Some(30),
        scale_down_by: 1.0,
    };

    fn free() -> CameraLimits {
        CameraLimits {
            mode: CameraMode::UserChoice,
            ..default_limits().camera
        }
    }

    const fn choice(height: i64, fps: i64, custom_bitrate_kbps: Option<i64>) -> CameraChoice {
        CameraChoice {
            height,
            fps,
            custom_bitrate_kbps,
        }
    }

    #[test]
    fn a_large_camera_goes_out_in_three_sizes_smallest_first() {
        let outgoing = camera_outgoing((1280, 720), FULL);
        let copy = |scale_down_by, max_bitrate, framerate| Layer {
            max_bitrate,
            max_framerate: Some(framerate),
            scale_down_by,
        };

        assert_eq!(outgoing.sizes, [320, 640, 1280]);
        assert_eq!(
            outgoing.layers,
            [copy(4.0, 160_000, 20), copy(2.0, 600_000, 30), FULL]
        );
    }

    #[rstest]
    #[case::an_upright_phone((720, 1280), &[320, 640, 1280])]
    #[case::a_small_one((640, 480), &[320, 640])]
    #[case::a_tiny_one((320, 240), &[320])]
    fn the_longer_side_decides_about_the_sizes(#[case] size: (u32, u32), #[case] sizes: &[u32]) {
        assert_eq!(camera_outgoing(size, FULL).sizes, sizes);
    }

    #[test]
    fn copies_are_cheaper_than_a_cheap_full_picture() {
        let full = Layer {
            max_bitrate: 400_000,
            max_framerate: Some(15),
            ..FULL
        };
        let layers = camera_outgoing((1280, 720), full).layers;

        let bitrates = layers.iter().map(|it| it.max_bitrate);
        assert_eq!(bitrates.collect::<Vec<_>>(), [100_000, 200_000, 400_000]);
        assert_eq!(layers[0].max_framerate, Some(15));
    }

    #[test]
    fn a_choice_does_not_count_where_everybody_has_the_same() {
        let limits = CameraLimits {
            default_resolution: 540,
            ..default_limits().camera
        };

        let fitted = choice(1080, 60, Some(3_500)).fitted(&limits);

        assert_eq!(fitted, choice(540, 30, None));
    }

    #[test]
    fn a_choice_becomes_the_nearest_that_is_allowed() {
        let limits = CameraLimits {
            allowed_resolutions: vec![540, 720],
            ..free()
        };

        assert_eq!(choice(900, 45, None).fitted(&limits), choice(720, 30, None));
    }

    #[rstest]
    #[case::too_much(true, Some(4_000))]
    #[case::not_to_be_chosen(false, None)]
    fn a_bitrate_stays_within_what_is_allowed(#[case] is_allowed: bool, #[case] kbps: Option<i64>) {
        let limits = CameraLimits {
            allow_custom_bitrate: is_allowed,
            ..free()
        };

        let fitted = choice(720, 30, Some(9_000)).fitted(&limits);

        assert_eq!(fitted.custom_bitrate_kbps, kbps);
    }

    #[test]
    fn the_plan_is_in_what_webrtc_counts_in() {
        let limits = CameraLimits {
            default_bitrate_kbps: 2_500,
            ..free()
        };

        let (capture, full) = camera_plan(choice(1080, 60, None), &limits);

        assert_eq!(capture.size, Some((1920, 1080)));
        assert_eq!(capture.framerate, 60);
        assert_eq!(full.max_bitrate, 2_500_000);
    }
}
