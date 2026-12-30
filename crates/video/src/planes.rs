//! Where the numbers of a picture are in the memory of a codec of Android.

/// Offsets and distances in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Places {
    /// Where the light begins.
    pub(crate) light: usize,
    /// From one number of a line to the next.
    pub(crate) light_step: usize,
    /// From one line to the next.
    pub(crate) light_stride: usize,
    /// Where each colour begins.
    pub(crate) blue: usize,
    pub(crate) red: usize,
    /// As for the light, the same for both.
    pub(crate) step: usize,
    pub(crate) stride: usize,
}

/// `MediaImage2::MEDIA_IMAGE_TYPE_YUV`.
const LIGHT_AND_COLOURS: u32 = 1;
/// So many numbers are before the planes.
const ABOUT_ALL: usize = 6;
/// So many are about each plane.
const ABOUT_ONE: usize = 5;

impl Places {
    /// What a decoder says about its pictures under the key `image-data`: a `MediaImage2` of
    /// `VideoAPI.h`, numbers of 32 bits. `None` if it is something that is not known here.
    ///
    /// The name of a format is not enough. The usual one, `COLOR_FormatYUV420Flexible`, leaves
    /// open whether the colours take turns: they do in most chips, and are apart in the
    /// decoders that Android brings itself.
    pub(crate) fn said(bytes: &[u8]) -> Option<Self> {
        let numbers: Vec<u32> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|number| u32::from_ne_bytes(*number))
            .collect();
        let (about, planes) = numbers.split_at_checked(ABOUT_ALL)?;
        let &[kind, count, _, _, _, room] = about else {
            return None;
        };
        // Of two bytes the second says more.
        let upper = match room {
            8 => 0,
            16 => 1,
            _ => return None,
        };
        let [light, blue, red, ..] = planes.as_chunks::<ABOUT_ONE>().0 else {
            return None;
        };
        let is_usual = kind == LIGHT_AND_COLOURS
            && count >= 3
            && light[3..] == [1, 1]
            && blue[3..] == [2, 2]
            && blue[1..] == red[1..];
        // One that goes backwards is larger than any memory.
        let number = |number: u32| i32::try_from(number).ok()?.try_into().ok();
        is_usual.then_some(Self {
            light: number(light[0])? + upper,
            light_step: number(light[1])?,
            light_stride: number(light[2])?,
            blue: number(blue[0])? + upper,
            red: number(red[0])? + upper,
            step: number(blue[1])?,
            stride: number(blue[2])?,
        })
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    type About = [u32; ABOUT_ONE];

    fn image(kind: u32, bits: u32, planes: [About; 3]) -> Vec<u8> {
        let about = [kind, 3, 64, 32, bits.min(10), bits];
        let numbers = about.into_iter().chain(planes.into_iter().flatten());
        // There is room for a fourth, which is not used.
        let numbers = numbers.chain([0; ABOUT_ONE]);
        numbers.flat_map(u32::to_ne_bytes).collect()
    }

    const LIGHT: About = [0, 1, 64, 1, 1];

    #[rstest]
    #[case::apart(8, [LIGHT, [2048, 1, 32, 2, 2], [2560, 1, 32, 2, 2]], [0, 1, 64, 2048, 2560, 1, 32])]
    #[case::in_turn(8, [LIGHT, [2048, 2, 64, 2, 2], [2049, 2, 64, 2, 2]], [0, 1, 64, 2048, 2049, 2, 64])]
    #[case::red_first(8, [LIGHT, [2049, 2, 64, 2, 2], [2048, 2, 64, 2, 2]], [0, 1, 64, 2049, 2048, 2, 64])]
    #[case::ten_bits(16, [[0, 2, 128, 1, 1], [4096, 4, 128, 2, 2], [4098, 4, 128, 2, 2]], [1, 2, 128, 4097, 4099, 4, 128])]
    fn the_planes_are_where_the_decoder_says(
        #[case] bits: u32,
        #[case] planes: [About; 3],
        #[case] places: [usize; 7],
    ) {
        let [light, light_step, light_stride, blue, red, step, stride] = places;
        let places = Places {
            light,
            light_step,
            light_stride,
            blue,
            red,
            step,
            stride,
        };
        assert_eq!(
            Places::said(&image(LIGHT_AND_COLOURS, bits, planes)),
            Some(places)
        );
    }

    #[rstest]
    #[case::other_kind(image(3, 8, [LIGHT, [1, 1, 32, 2, 2], [2, 1, 32, 2, 2]]))]
    #[case::other_bits(image(1, 12, [LIGHT, [1, 1, 32, 2, 2], [2, 1, 32, 2, 2]]))]
    #[case::more_colours(image(1, 8, [LIGHT, [1, 1, 64, 1, 1], [2, 1, 64, 1, 1]]))]
    #[case::backwards(image(1, 8, [LIGHT, [1, 1, 32_u32.wrapping_neg(), 2, 2], [2, 1, 32_u32.wrapping_neg(), 2, 2]]))]
    #[case::cut_off(image(1, 8, [LIGHT; 3])[..60].to_vec())]
    #[case::nothing(Vec::new())]
    fn what_is_not_known_is_not_guessed(#[case] said: Vec<u8>) {
        assert_eq!(Places::said(&said), None);
    }
}
