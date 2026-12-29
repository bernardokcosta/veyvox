//! What a device may be asked for while a call goes on. A phone that is hot or nearly empty
//! sends fewer pictures, and smaller ones if that is not enough. Nothing that somebody chose
//! is changed by it: that counts again as soon as the device is well.

use serde::{Deserialize, Serialize};

use crate::engine::{Layer, Outgoing};

/// How much of the device the call may use for pictures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    /// It is hot, and would soon slow everything down by itself, the sound too.
    Least,
    /// It gets warm, or somebody wants to spare the battery.
    Spare,
    /// Whatever was chosen.
    #[default]
    Full,
}

impl Effort {
    /// Pictures per second, where half as many are still seen as movement.
    const SPARE_FRAMERATE: u32 = 20;
    const LEAST_FRAMERATE: u32 = 12;

    const fn framerate(self) -> Option<u32> {
        match self {
            Self::Full => None,
            Self::Spare => Some(Self::SPARE_FRAMERATE),
            Self::Least => Some(Self::LEAST_FRAMERATE),
        }
    }

    /// How many times smaller the sides of a picture are.
    const fn scale(self) -> u32 {
        match self {
            Self::Full | Self::Spare => 1,
            Self::Least => 2,
        }
    }

    /// The same with less work. The sizes stay as many: that is settled when it starts.
    #[must_use]
    pub fn ease(self, mut outgoing: Outgoing) -> Outgoing {
        let Some(most) = self.framerate() else {
            return outgoing;
        };
        let scale = self.scale();
        for layer in &mut outgoing.layers {
            *layer = Layer {
                max_bitrate: layer.max_bitrate / scale,
                max_framerate: Some(layer.max_framerate.map_or(most, |rate| rate.min(most))),
                scale_down_by: layer.scale_down_by * f64::from(scale),
            };
        }
        for size in &mut outgoing.sizes {
            *size = size.div_ceil(scale);
        }
        outgoing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::camera_outgoing;

    const FULL: Layer = Layer {
        max_bitrate: 2_000_000,
        max_framerate: Some(30),
        scale_down_by: 1.0,
    };

    fn eased(effort: Effort) -> Outgoing {
        effort.ease(camera_outgoing((1280, 720), FULL))
    }

    #[test]
    fn a_device_that_is_well_sends_what_was_chosen() {
        assert_eq!(eased(Effort::Full), camera_outgoing((1280, 720), FULL));
    }

    #[test]
    fn a_warm_device_sends_fewer_pictures_of_the_same_size() {
        let outgoing = eased(Effort::Spare);

        assert_eq!(outgoing.sizes, [320, 640, 1280]);
        assert_eq!(outgoing.layers[2].max_framerate, Some(20));
        assert_eq!(outgoing.layers[2].max_bitrate, FULL.max_bitrate);
    }

    #[test]
    fn a_hot_device_sends_smaller_ones_too() {
        let outgoing = eased(Effort::Least);

        assert_eq!(outgoing.sizes, [160, 320, 640]);
        let full = outgoing.layers[2];
        assert_eq!(
            (full.max_framerate, full.max_bitrate),
            (Some(12), 1_000_000)
        );
        assert!((full.scale_down_by - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn fewer_pictures_than_that_stay_as_few() {
        let slow = Layer {
            max_framerate: Some(5),
            ..FULL
        };
        let outgoing = Effort::Spare.ease(camera_outgoing((1280, 720), slow));

        assert_eq!(outgoing.layers[2].max_framerate, Some(5));
    }

    #[test]
    fn what_had_no_limit_has_one() {
        let free = Layer {
            max_framerate: None,
            ..FULL
        };
        let outgoing = Effort::Least.ease(camera_outgoing((300, 200), free));

        assert_eq!(outgoing.layers[0].max_framerate, Some(12));
    }
}
