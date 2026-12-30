//! The icon of a window.

use x11rb::protocol::xproto::Window;

use super::display::Display;
use crate::{Image, Size, pixels::shrink};

/// The size of the icons of programs.
const ICON: Size = Size::new(32, 32);
/// How much a program may say about its icons, in numbers of 32 bits: some have a dozen.
const MOST: u32 = 512 * 1024;

pub(super) fn icon(display: &Display, window: Window) -> Option<Image> {
    best(&display.numbers(window, display.atoms._NET_WM_ICON, MOST))
}

/// The smallest icon that is large enough, or the largest one. Each begins with its two sides,
/// and then comes a number for each pixel.
fn best(numbers: &[u32]) -> Option<Image> {
    let mut rest = numbers;
    let icons = std::iter::from_fn(|| {
        let (&[width, height], after) = rest.split_first_chunk()?;
        let size = Size::new(width, height);
        let length = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
        let (pixels, after) = after.split_at_checked(length)?;
        rest = after;
        Some((size, pixels))
    });
    let (size, pixels) = icons
        .filter(|(size, _)| !size.is_empty())
        .min_by_key(|(size, _)| {
            let is_small = size.width < ICON.width;
            (is_small, size.width.abs_diff(ICON.width))
        })?;

    let width = size.width as usize;
    Some(shrink(size, ICON, |x, y| {
        let [solid, red, green, blue] = pixels[y * width + x].to_be_bytes();
        [red, green, blue, solid]
    }))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// An icon of one colour, as programs say it.
    fn said(side: u32, colour: u32) -> Vec<u32> {
        let mut said = vec![side, side];
        said.resize(2 + (side * side) as usize, colour);
        said
    }

    #[rstest]
    #[case::the_next_larger(&[(16, 1), (48, 2), (256, 3)], 2)]
    #[case::the_right_one(&[(256, 1), (32, 2), (48, 3)], 2)]
    #[case::the_largest_of_small_ones(&[(16, 1), (24, 2)], 2)]
    fn the_icon_that_fits_best_is_taken(#[case] icons: &[(u32, u32)], #[case] blue: u8) {
        let all: Vec<u32> = icons
            .iter()
            .flat_map(|&(side, colour)| said(side, 0xff00_0000 | colour))
            .collect();
        let image = best(&all).unwrap();

        assert_eq!(image.size, ICON);
        assert_eq!(image.rgba[..4], [0, 0, blue, 255]);
    }

    #[rstest]
    #[case::nothing(&[])]
    #[case::only_sides(&[16, 16])]
    #[case::too_large(&[u32::MAX, u32::MAX, 1, 2, 3])]
    #[case::empty(&[0, 0])]
    fn what_is_no_icon_is_left_out(#[case] numbers: &[u32]) {
        assert_eq!(best(numbers), None);
    }
}
