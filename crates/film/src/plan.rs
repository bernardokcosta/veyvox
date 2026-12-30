//! What becomes of a film that is made smaller.

/// Films with fewer bytes are sent as they are.
pub const HEAVY: u64 = 8 * 1024 * 1024;
/// So are films with more: it would take too long.
pub const LARGEST: u64 = 400 * 1024 * 1024;
/// The shorter side of the new pictures, at most.
const SIDE: u32 = 720;
/// A film with fewer bits a second has nothing left to give.
const LIGHT: u64 = 2_000_000;
/// Bits a second for pictures of 1280 by 720.
const BITS: f64 = 1_800_000.0;
/// Less is not worth saving, and even small pictures would suffer.
const FEWEST_BITS: f64 = 200_000.0;
const USUAL: f64 = 1280.0 * 720.0;
/// The new file has to be at least a tenth smaller.
const WORTH_IT: (u64, u64) = (9, 10);

/// How the pictures of a film are encoded again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// The new size of its pictures.
    pub size: (u32, u32),
    /// Bits a second for them.
    pub bitrate: u32,
}

impl Plan {
    /// For a file with so many bytes, whose pictures have this size and go on for so long.
    /// `None` if it is better sent as it is.
    #[must_use]
    pub fn new(bytes: u64, (width, height): (u32, u32), length_us: i64) -> Option<Self> {
        let is_worth_it = (HEAVY..=LARGEST).contains(&bytes);
        if !is_worth_it || width < 2 || height < 2 {
            return None;
        }
        let length_us = u64::try_from(length_us).ok().filter(|&length| length > 0)?;
        if bytes * 8 * 1_000 / (length_us / 1_000).max(1) < LIGHT {
            return None;
        }

        let short = width.min(height);
        let fitted = |side: u32| {
            let side = u64::from(side) * u64::from(SIDE.min(short)) / u64::from(short);
            // Encoders want even numbers.
            u32::try_from(side / 2 * 2).unwrap_or(SIDE).max(2)
        };
        let size = (fitted(width), fitted(height));
        // Large pictures need less for each pixel than small ones.
        let share = f64::from(size.0) * f64::from(size.1) / USUAL;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is neither below nothing nor more than a card can encode"
        )]
        let bitrate = (BITS * share.powf(0.95)).max(FEWEST_BITS) as u32;
        Some(Self { size, bitrate })
    }

    /// Whether a file became so much smaller that it is sent instead of the first one.
    #[must_use]
    pub const fn is_worth_it(before: u64, after: u64) -> bool {
        after * WORTH_IT.1 < before * WORTH_IT.0
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const MB: u64 = 1024 * 1024;
    const MINUTE: i64 = 60_000_000;

    #[rstest]
    #[case::large((3840, 2160), Some((1280, 720)))]
    #[case::held_upright((1080, 1920), Some((720, 1280)))]
    #[case::small((640, 360), Some((640, 360)))]
    #[case::odd((851, 481), Some((850, 480)))]
    #[case::wide((2560, 1080), Some((1706, 720)))]
    #[case::nothing((0, 0), None)]
    fn the_shorter_side_is_720_at_most(
        #[case] size: (u32, u32),
        #[case] expected: Option<(u32, u32)>,
    ) {
        let plan = Plan::new(100 * MB, size, MINUTE);
        assert_eq!(plan.map(|plan| plan.size), expected);
    }

    #[rstest]
    #[case::small(8 * MB - 1, 10_000_000, false)]
    #[case::short(8 * MB, 10_000_000, true)]
    #[case::light_already(14 * MB, MINUTE, false)]
    #[case::long(400 * MB, 10 * MINUTE, true)]
    #[case::too_large(400 * MB + 1, MINUTE, false)]
    #[case::of_no_length(100 * MB, 0, false)]
    fn only_heavy_films_become_smaller(
        #[case] bytes: u64,
        #[case] length_us: i64,
        #[case] expected: bool,
    ) {
        assert_eq!(
            Plan::new(bytes, (1920, 1080), length_us).is_some(),
            expected
        );
    }

    #[test]
    fn a_smaller_picture_gets_fewer_bits() {
        let of = |size| Plan::new(100 * MB, size, MINUTE).unwrap().bitrate;
        assert_eq!(of((1920, 1080)), 1_800_000);
        assert!((400_000..500_000).contains(&of((640, 360))));
    }

    #[test]
    fn a_tenth_has_to_be_saved() {
        assert!(Plan::is_worth_it(100, 89));
        assert!(!Plan::is_worth_it(100, 90));
    }
}
