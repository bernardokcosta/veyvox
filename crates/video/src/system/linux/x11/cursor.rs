//! The pointer, which is not part of what the X server gives.

use x11rb::protocol::{
    xfixes::{ConnectionExt as _, GetCursorImageReply},
    xproto::{ConnectionExt as _, Window},
};

use super::{
    Result,
    display::{Area, Display},
};
use crate::pixels::{BYTES, Order};

/// Where the pointer is on what is captured, and what it looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cursor {
    x: i32,
    y: i32,
    width: usize,
    /// Each with how solid it is, which the colours are already darker by.
    pixels: Vec<u32>,
}

impl Cursor {
    /// The pointer over a part of the screen. `None` while it is elsewhere.
    pub(super) fn on_screen(display: &Display, area: Area) -> Result<Option<Self>> {
        if !display.can.cursor {
            return Ok(None);
        }
        let image = display.connection.xfixes_get_cursor_image()?.reply()?;
        let is_there = is_within(area, i32::from(image.x), i32::from(image.y));
        Ok(is_there.then(|| Self::at(image, area.x.into(), area.y.into())))
    }

    /// The pointer over a window, which is on the desktop with this one of all windows there.
    pub(super) fn on_window(
        display: &Display,
        window: Window,
        top: Window,
        area: Area,
    ) -> Result<Option<Self>> {
        if !display.can.cursor {
            return Ok(None);
        }
        let (connection, root) = (&display.connection, display.root());
        let image = connection.xfixes_get_cursor_image()?;
        let place = connection.translate_coordinates(window, root, 0, 0)?;
        let (image, place) = (image.reply()?, place.reply()?);
        let under = connection.translate_coordinates(root, root, image.x, image.y)?;
        // Over another window that is in front of this one it is not shown.
        if under.reply()?.child != top {
            return Ok(None);
        }

        let (x, y) = (i32::from(place.dst_x), i32::from(place.dst_y));
        let inside = Area { x: 0, y: 0, ..area };
        let is_there = is_within(inside, i32::from(image.x) - x, i32::from(image.y) - y);
        Ok(is_there.then(|| Self::at(image, x, y)))
    }

    fn at(image: GetCursorImageReply, left: i32, top: i32) -> Self {
        Self {
            x: i32::from(image.x) - i32::from(image.xhot) - left,
            y: i32::from(image.y) - i32::from(image.yhot) - top,
            width: image.width.into(),
            pixels: image.cursor_image,
        }
    }

    /// Draws it over a picture whose lines follow each other.
    pub(super) fn draw(&self, picture: &mut [u8], area: Area, order: Order) {
        let width = usize::from(area.width);
        let place = |start: i32, by: usize, side: usize| {
            let place = usize::try_from(start.checked_add(i32::try_from(by).ok()?)?).ok()?;
            (place < side).then_some(place)
        };
        let lines = self.pixels.chunks(self.width.max(1)).enumerate();
        for (y, line) in lines {
            let Some(y) = place(self.y, y, area.height.into()) else {
                continue;
            };
            for (x, pixel) in line.iter().enumerate() {
                let Some(x) = place(self.x, x, width) else {
                    continue;
                };
                let start = (y * width + x) * BYTES;
                let Some(below) = picture.get_mut(start..start + BYTES) else {
                    continue;
                };
                let [solid, colours @ ..] = pixel.to_be_bytes();
                for (place, colour) in order.places().into_iter().zip(colours) {
                    let left = u32::from(below[place]) * u32::from(u8::MAX - solid);
                    let left = u8::try_from(left / u32::from(u8::MAX)).unwrap_or(u8::MAX);
                    below[place] = colour.saturating_add(left);
                }
            }
        }
    }
}

fn is_within(area: Area, x: i32, y: i32) -> bool {
    let is_inside = |value: i32, start: i16, length: u16| {
        let start = i32::from(start);
        (start..start + i32::from(length)).contains(&value)
    };
    is_inside(x, area.x, area.width) && is_inside(y, area.y, area.height)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const AREA: Area = Area {
        x: 0,
        y: 0,
        width: 3,
        height: 2,
    };

    fn drawn(x: i32, y: i32, pixels: Vec<u32>) -> Vec<u8> {
        let mut picture = vec![100; 3 * 2 * BYTES];
        let cursor = Cursor {
            x,
            y,
            width: 2,
            pixels,
        };
        cursor.draw(&mut picture, AREA, Order::Bgrx);
        picture
    }

    #[test]
    fn it_covers_what_is_below_as_far_as_it_is_solid() {
        let picture = drawn(0, 0, vec![0xffff_0000, 0, 0x8000_0080, 0]);

        assert_eq!(picture[..8], [0, 0, 255, 100, 100, 100, 100, 100]);
        assert_eq!(picture[12..16], [177, 49, 49, 100]);
    }

    #[rstest]
    #[case::left(-1, 0, &[0, 3])]
    #[case::right(2, 0, &[2, 5])]
    #[case::above(0, -1, &[0, 1])]
    #[case::below(1, 1, &[4, 5])]
    #[case::away(7, 0, &[])]
    fn what_is_beyond_the_edge_is_not_drawn(
        #[case] x: i32,
        #[case] y: i32,
        #[case] covered: &[usize],
    ) {
        let picture = drawn(x, y, vec![0xff00_0000; 4]);

        let found: Vec<usize> = (0..6).filter(|pixel| picture[pixel * BYTES] == 0).collect();
        assert_eq!(found, covered);
    }
}
