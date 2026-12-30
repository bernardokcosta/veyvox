//! What a camera can do.

use super::{
    device::{Device, Pause, Sides},
    frames::Kind,
};
use crate::{Size, camera::Mode};

/// Sizes to choose from where a camera can do any.
const USUAL: [(u32, u32); 7] = [
    (320, 240),
    (640, 360),
    (640, 480),
    (960, 540),
    (1280, 720),
    (1920, 1080),
    (3840, 2160),
];
/// How fast a camera is that does not say it.
const ORDINARY: Pause = Pause {
    seconds: 1,
    pictures: 30,
};

/// A mode, and how to ask for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Offer {
    pub(super) mode: Mode,
    pub(super) kind: Kind,
    pub(super) format: [u8; 4],
    pub(super) pause: Pause,
}

/// All modes that this can read.
pub(super) fn offers(device: &Device) -> Vec<Offer> {
    let mut found = Vec::new();
    for format in device.formats() {
        let Some(kind) = Kind::of(format) else {
            continue;
        };
        let sizes = device.sizes(format);
        for size in sizes.iter().flat_map(possible) {
            let mut pauses = device.pauses(format, size.width, size.height);
            if pauses.is_empty() {
                pauses.push(ORDINARY);
            }
            found.extend(pauses.into_iter().map(|pause| Offer {
                mode: Mode {
                    size,
                    rate: f64::from(pause.pictures) / f64::from(pause.seconds.max(1)),
                    is_compressed: kind == Kind::Jpeg,
                },
                kind,
                format,
                pause,
            }));
        }
    }
    found
}

/// The sizes to choose from. Only even ones can be encoded.
fn possible(sides: &Sides) -> Vec<Size> {
    let all = match *sides {
        Sides::One(width, height) => vec![(width, height)],
        Sides::Between { least, most, step } => {
            let fits = |side: u32, least: u32, most: u32, step: u32| {
                (least..=most).contains(&side) && (side - least).is_multiple_of(step.max(1))
            };
            let usual = USUAL.into_iter().filter(|&(width, height)| {
                fits(width, least.0, most.0, step.0) && fits(height, least.1, most.1, step.1)
            });
            usual.chain([most]).collect()
        }
    };
    let mut found: Vec<Size> = all
        .into_iter()
        .map(|(width, height)| Size::new(width, height))
        .filter(|size| !size.is_empty() && *size == size.even())
        .collect();
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::one(Sides::One(800, 600), &[(800, 600)])]
    #[case::odd(Sides::One(801, 600), &[])]
    #[case::any(
        Sides::Between { least: (2, 2), most: (1280, 720), step: (2, 2) },
        &[(320, 240), (640, 360), (640, 480), (960, 540), (1280, 720)]
    )]
    #[case::only_in_steps(
        Sides::Between { least: (160, 120), most: (800, 600), step: (160, 120) },
        &[(320, 240), (640, 360), (640, 480), (800, 600)]
    )]
    fn sizes_are_what_a_camera_can_do(#[case] sides: Sides, #[case] expected: &[(u32, u32)]) {
        let found: Vec<(u32, u32)> = possible(&sides)
            .into_iter()
            .map(|size| (size.width, size.height))
            .collect();

        assert_eq!(found, expected);
    }
}
