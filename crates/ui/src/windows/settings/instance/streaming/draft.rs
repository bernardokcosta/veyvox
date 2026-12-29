//! What an admin changes about screens and cameras before it is saved.

use serde_json::{Value, json};
use veyvox_protocol::admin::{
    CameraLimits, CameraMode, ChangeCamera, ChangeStreaming, Resolution, StreamingLimits,
};

use super::bitrates::Bitrates;

/// From here on a computer has a lot to do.
const DEMANDING_LINES: i64 = 1440;
const DEMANDING_FRAMERATE: i64 = 75;
/// The least the lowest and the highest bitrate of a camera are apart.
pub(super) const CAMERA_GAP: i64 = 100;
pub(super) const LEAST_KBPS: i64 = 100;
pub(super) const MOST_KBPS: i64 = 1_000_000;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Draft {
    pub(super) limits: StreamingLimits,
    pub(super) bitrates: Bitrates,
}

/// Adds it or takes it away, but one stays. In their order.
fn toggled<T: Copy + PartialEq>(chosen: &[T], one: T, order: impl Fn(&T) -> i64) -> Vec<T> {
    let mut next: Vec<T> = chosen.iter().copied().filter(|it| *it != one).collect();
    let was_chosen = next.len() < chosen.len();
    if !was_chosen || next.is_empty() {
        next.push(one);
    }
    next.sort_by_key(order);
    next
}

fn is_demanding(resolutions: &[i64], framerates: &[i64]) -> bool {
    resolutions.iter().any(|lines| *lines >= DEMANDING_LINES)
        || framerates.iter().any(|it| *it >= DEMANDING_FRAMERATE)
}

/// What is chosen by itself, if it can still be chosen.
fn still(chosen: i64, allowed: &[i64]) -> i64 {
    if allowed.contains(&chosen) {
        chosen
    } else {
        allowed.first().copied().unwrap_or(chosen)
    }
}

impl Draft {
    pub(super) fn of(limits: StreamingLimits) -> Self {
        Self {
            bitrates: Bitrates::of(limits.bitrate_matrix_overrides.as_ref()),
            limits,
        }
    }

    pub(super) fn toggle_resolution(&mut self, resolution: Resolution) {
        let allowed = &mut self.limits.allowed_resolutions;
        *allowed = toggled(allowed, resolution, |it| match it {
            Resolution::Lines(lines) => *lines,
            Resolution::Native => i64::MAX,
        });
    }

    pub(super) fn toggle_framerate(&mut self, framerate: i64) {
        let allowed = &mut self.limits.allowed_framerates;
        *allowed = toggled(allowed, framerate, |it| *it);
    }

    /// The sizes that have a bitrate of their own.
    pub(super) fn lines(&self) -> Vec<i64> {
        let allowed = self.limits.allowed_resolutions.iter();
        allowed
            .filter_map(|it| match it {
                Resolution::Lines(lines) => Some(*lines),
                Resolution::Native => None,
            })
            .collect()
    }

    pub(super) fn is_demanding(&self) -> bool {
        let is_native = self
            .limits
            .allowed_resolutions
            .contains(&Resolution::Native);
        is_native || is_demanding(&self.lines(), &self.limits.allowed_framerates)
    }

    /// All of it, as it should be from now on.
    pub(super) fn change(&self) -> ChangeStreaming {
        let limits = &self.limits;
        ChangeStreaming {
            max_bitrate_kbps: Some(number(limits.max_bitrate_kbps)),
            min_bitrate_kbps: Some(number(limits.min_bitrate_kbps)),
            bitrate_step_kbps: Some(number(limits.bitrate_step_kbps)),
            allowed_resolutions: Some(
                limits
                    .allowed_resolutions
                    .iter()
                    .map(|it| match it {
                        Resolution::Lines(lines) => json!(lines),
                        Resolution::Native => json!("native"),
                    })
                    .collect(),
            ),
            allowed_framerates: Some(values(&limits.allowed_framerates)),
            max_resolution: Some(number(limits.max_resolution)),
            max_framerate: Some(number(limits.max_framerate)),
            bitrate_matrix_overrides: self.bitrates.change(),
            allow_custom_bitrate: Some(limits.allow_custom_bitrate),
            camera: Some(camera_change(&limits.camera)),
        }
    }
}

fn camera_change(camera: &CameraLimits) -> ChangeCamera {
    let mode = match camera.mode {
        CameraMode::Fixed => "fixed",
        CameraMode::UserChoice => "user-choice",
    };
    ChangeCamera {
        mode: Some(mode.to_owned()),
        default_resolution: Some(camera.default_resolution),
        default_framerate: Some(camera.default_framerate),
        default_bitrate_kbps: Some(number(camera.default_bitrate_kbps)),
        allowed_resolutions: Some(values(&camera.allowed_resolutions)),
        allowed_framerates: Some(values(&camera.allowed_framerates)),
        min_bitrate_kbps: Some(number(camera.min_bitrate_kbps)),
        max_bitrate_kbps: Some(number(camera.max_bitrate_kbps)),
        allow_custom_bitrate: Some(camera.allow_custom_bitrate),
    }
}

fn values(numbers: &[i64]) -> Vec<Value> {
    numbers.iter().map(|it| json!(it)).collect()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "none of these is anywhere near where that begins"
)]
pub(super) const fn number(value: i64) -> f64 {
    value as f64
}

/// What an admin changes about cameras. What is chosen by itself always stays possible.
pub(super) trait Camera {
    fn toggle_resolution(&mut self, lines: i64);
    fn toggle_framerate(&mut self, framerate: i64);
    fn set_least(&mut self, kbps: i64);
    fn set_most(&mut self, kbps: i64);
    fn set_default(&mut self, kbps: i64);
    fn is_demanding(&self) -> bool;
}

impl Camera for CameraLimits {
    fn toggle_resolution(&mut self, lines: i64) {
        self.allowed_resolutions = toggled(&self.allowed_resolutions, lines, |it| *it);
        self.default_resolution = still(self.default_resolution, &self.allowed_resolutions);
    }

    fn toggle_framerate(&mut self, framerate: i64) {
        self.allowed_framerates = toggled(&self.allowed_framerates, framerate, |it| *it);
        self.default_framerate = still(self.default_framerate, &self.allowed_framerates);
    }

    fn set_least(&mut self, kbps: i64) {
        self.min_bitrate_kbps = kbps.max(LEAST_KBPS).min(self.max_bitrate_kbps - CAMERA_GAP);
        self.default_bitrate_kbps = self.default_bitrate_kbps.max(self.min_bitrate_kbps);
    }

    fn set_most(&mut self, kbps: i64) {
        self.max_bitrate_kbps = kbps.min(MOST_KBPS).max(self.min_bitrate_kbps + CAMERA_GAP);
        self.default_bitrate_kbps = self.default_bitrate_kbps.min(self.max_bitrate_kbps);
    }

    fn set_default(&mut self, kbps: i64) {
        self.default_bitrate_kbps = kbps.max(self.min_bitrate_kbps).min(self.max_bitrate_kbps);
    }

    fn is_demanding(&self) -> bool {
        is_demanding(&self.allowed_resolutions, &self.allowed_framerates)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        let limits = json!({
            "maxBitrateKbps": 50000, "minBitrateKbps": 500, "bitrateStepKbps": 500,
            "allowedResolutions": [720, 1080], "allowedFramerates": [30, 60],
            "maxResolution": 1080, "maxFramerate": 60, "bitrateMatrixOverrides": null,
            "allowCustomBitrate": true,
            "camera": {
                "mode": "fixed", "defaultResolution": 720, "defaultFramerate": 30,
                "defaultBitrateKbps": 2000, "allowedResolutions": [540, 720, 1080],
                "allowedFramerates": [30, 60], "minBitrateKbps": 300,
                "maxBitrateKbps": 4000, "allowCustomBitrate": true,
            },
        });
        Draft::of(serde_json::from_value(limits).unwrap())
    }

    #[test]
    fn the_whole_screen_is_the_last_of_the_sizes() {
        let mut draft = draft();
        draft.toggle_resolution(Resolution::Native);
        draft.toggle_resolution(Resolution::Lines(540));

        assert_eq!(
            draft.limits.allowed_resolutions,
            [
                Resolution::Lines(540),
                Resolution::Lines(720),
                Resolution::Lines(1080),
                Resolution::Native
            ]
        );
        assert_eq!(draft.lines(), [540, 720, 1080]);
        assert!(draft.is_demanding());
    }

    #[test]
    fn one_size_and_one_framerate_stay() {
        let mut draft = draft();
        for framerate in [30, 60, 60] {
            draft.toggle_framerate(framerate);
        }

        assert_eq!(draft.limits.allowed_framerates, [60]);
    }

    #[test]
    fn many_pictures_a_second_are_demanding() {
        let mut draft = draft();
        assert!(!draft.is_demanding());

        draft.toggle_framerate(75);
        assert!(draft.is_demanding());
    }

    #[test]
    fn a_camera_begins_with_something_it_can_have() {
        let mut camera = draft().limits.camera;
        camera.toggle_resolution(720);
        assert_eq!(camera.default_resolution, 540);

        camera.set_least(2500);
        assert_eq!(camera.default_bitrate_kbps, 2500);
        camera.set_most(1);
        assert_eq!(camera.max_bitrate_kbps, 2600);
        camera.set_default(9000);
        assert_eq!(camera.default_bitrate_kbps, 2600);
        camera.set_least(9000);
        assert_eq!(camera.min_bitrate_kbps, 2500);
    }

    #[test]
    fn everything_is_sent_in_the_words_of_the_server() {
        let mut draft = draft();
        draft.toggle_resolution(Resolution::Native);
        draft.limits.camera.mode = CameraMode::UserChoice;
        let sent = serde_json::to_value(draft.change()).unwrap();

        assert_eq!(sent["allowedResolutions"], json!([720, 1080, "native"]));
        assert_eq!(sent["bitrateMatrixOverrides"], Value::Null);
        assert!(
            sent.as_object()
                .unwrap()
                .contains_key("bitrateMatrixOverrides")
        );
        assert_eq!(sent["camera"]["mode"], json!("user-choice"));
    }
}
