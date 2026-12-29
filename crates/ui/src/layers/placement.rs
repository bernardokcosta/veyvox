//! Where something goes that belongs next to something else.

use dioxus::html::geometry::{Pixels, PixelsRect, PixelsSize, euclid::Point2D};

/// The upper left corner of something in the window.
pub(crate) type Corner = Point2D<f64, Pixels>;

/// This much stays free at the edges of the window.
pub(super) const MARGIN: f64 = 8.0;

/// On which side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Above,
    Below,
    Left,
    Right,
}

/// How it lines up along that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Align {
    #[default]
    Center,
    /// At the edge where reading from left to right, or from the top, begins.
    Start,
    End,
}

/// The corner of something of this size, `gap` away from what it belongs to. Goes to the
/// other side if there is only room there, and never leaves the window.
pub(super) fn beside(
    around: &PixelsRect,
    size: PixelsSize,
    window: PixelsSize,
    at: Side,
    align: Align,
    gap: f64,
) -> Corner {
    let aligned = |begin: f64, length: f64, own: f64| match align {
        Align::Center => begin + (length - own) / 2.0,
        Align::Start => begin,
        Align::End => begin + length - own,
    };
    let left = aligned(around.min_x(), around.width(), size.width);
    let top = aligned(around.min_y(), around.height(), size.height);
    let above = around.min_y() - size.height - gap;
    let below = around.max_y() + gap;
    let left_of = around.min_x() - size.width - gap;
    let right_of = around.max_x() + gap;
    let fits_below = below + size.height <= window.height - MARGIN;
    let fits_right = right_of + size.width <= window.width - MARGIN;

    let corner = match at {
        Side::Above if above < MARGIN && fits_below => (left, below),
        Side::Above => (left, above),
        Side::Below if !fits_below && above >= MARGIN => (left, above),
        Side::Below => (left, below),
        Side::Left if left_of < MARGIN && fits_right => (right_of, top),
        Side::Left => (left_of, top),
        Side::Right if !fits_right && left_of >= MARGIN => (left_of, top),
        Side::Right => (right_of, top),
    };
    inside(corner.into(), size, window)
}

/// The nearest corner at which something of this size is inside the window.
pub(super) fn inside(corner: Corner, size: PixelsSize, window: PixelsSize) -> Corner {
    let clamp = |at: f64, own: f64, all: f64| at.min(all - own - MARGIN).max(MARGIN);
    Corner::new(
        clamp(corner.x, size.width, window.width),
        clamp(corner.y, size.height, window.height),
    )
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const WINDOW: PixelsSize = PixelsSize::new(1000.0, 600.0);
    const SIZE: PixelsSize = PixelsSize::new(200.0, 100.0);

    fn button(x: f64, y: f64) -> PixelsRect {
        PixelsRect::new((x, y).into(), PixelsSize::new(40.0, 20.0))
    }

    #[rstest]
    #[case(Side::Above, (420.0, 192.0))]
    #[case(Side::Below, (420.0, 328.0))]
    #[case(Side::Left, (292.0, 260.0))]
    #[case(Side::Right, (548.0, 260.0))]
    fn it_goes_to_the_side_that_was_asked_for(#[case] side: Side, #[case] corner: (f64, f64)) {
        let around = button(500.0, 300.0);

        assert_eq!(
            beside(&around, SIZE, WINDOW, side, Align::Center, 8.0),
            corner.into()
        );
    }

    #[rstest]
    #[case(Side::Above, button(500.0, 20.0), 48.0)]
    #[case(Side::Below, button(500.0, 560.0), 452.0)]
    fn it_flips_where_there_is_no_room(
        #[case] side: Side,
        #[case] around: PixelsRect,
        #[case] top: f64,
    ) {
        assert_eq!(
            beside(&around, SIZE, WINDOW, side, Align::Center, 8.0).y,
            top
        );
    }

    #[rstest]
    #[case(Align::Start, 500.0)]
    #[case(Align::End, 340.0)]
    fn it_lines_up_with_an_edge(#[case] align: Align, #[case] left: f64) {
        let around = button(500.0, 300.0);

        assert_eq!(
            beside(&around, SIZE, WINDOW, Side::Below, align, 8.0).x,
            left
        );
    }

    #[test]
    fn it_never_leaves_the_window() {
        let corner = inside((990.0, 590.0).into(), SIZE, WINDOW);
        assert_eq!(corner, (792.0, 492.0).into());

        let too_large = PixelsSize::new(2000.0, 2000.0);
        assert_eq!(
            inside((50.0, 50.0).into(), too_large, WINDOW),
            (8.0, 8.0).into()
        );
    }
}
