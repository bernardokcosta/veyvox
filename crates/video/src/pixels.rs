//! Pictures as a screen has them: red, green and blue in four bytes.

use std::sync::Arc;

use yuv::{
    BufferStoreMut, YuvConversionMode, YuvError, YuvPlanarImageMut, YuvRange, YuvStandardMatrix,
    bgra_to_yuv420, rgba_to_yuv420,
};

use crate::{Image, MemoryPicture, Part, Picture, PlanesMut, Size};

/// Bytes of a pixel.
pub(crate) const BYTES: usize = 4;

/// Where the colours are in a pixel. The fourth byte means nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Bgrx,
    Rgbx,
}

impl Order {
    /// The places of red, green and blue.
    pub(crate) const fn places(self) -> [usize; 3] {
        match self {
            Self::Bgrx => [2, 1, 0],
            Self::Rgbx => [0, 1, 2],
        }
    }
}

/// A picture of a screen, in memory of somebody else.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pixels<'a> {
    pub(crate) bytes: &'a [u8],
    /// Bytes from one line to the next.
    pub(crate) stride: usize,
    pub(crate) size: Size,
    pub(crate) order: Order,
}

impl Pixels<'_> {
    /// The picture as encoders take it, in another size.
    pub(crate) fn picture(&self, size: Size) -> Arc<dyn Picture> {
        // An odd last line or column is left out: nobody sees it, and the rest stays sharp.
        let whole = self.size.even();
        let mut picture = MemoryPicture::new(whole);
        if let Err(error) = self.write(picture.planes_mut(), whole.width) {
            tracing::warn!(%error, "a picture stays black");
        }
        Arc::new(picture).part(Part::all(whole), size)
    }

    /// Writes as many lines as there are.
    fn write(&self, to: PlanesMut<'_>, width: u32) -> Result<(), YuvError> {
        let PlanesMut {
            y,
            u,
            v,
            y_stride,
            uv_stride,
        } = to;
        let line = width as usize * BYTES;
        let lines = (self.bytes.len() + self.stride.saturating_sub(line)) / self.stride.max(1);
        let lines = lines.min(y.len() / y_stride.max(1)) / 2 * 2;
        if lines == 0 {
            return Ok(());
        }
        let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        let (light, colours) = (lines * y_stride, lines / 2 * uv_stride);
        let mut image = YuvPlanarImageMut {
            y_plane: BufferStoreMut::Borrowed(&mut y[..light]),
            y_stride: number(y_stride),
            u_plane: BufferStoreMut::Borrowed(&mut u[..colours]),
            u_stride: number(uv_stride),
            v_plane: BufferStoreMut::Borrowed(&mut v[..colours]),
            v_stride: number(uv_stride),
            width,
            height: number(lines),
        };
        let convert = match self.order {
            Order::Bgrx => bgra_to_yuv420,
            Order::Rgbx => rgba_to_yuv420,
        };
        convert(
            &mut image,
            self.bytes,
            number(self.stride),
            YuvRange::Limited,
            YuvStandardMatrix::Bt601,
            YuvConversionMode::Balanced,
        )
    }

    /// A small picture to show, not larger than this.
    pub(crate) fn image(&self, most: Size) -> Image {
        let [red, green, blue] = self.order.places();
        shrink(self.size, self.size.fit_into(most), |x, y| {
            let start = y * self.stride + x * BYTES;
            self.bytes
                .get(start..start + BYTES)
                .map_or([0, 0, 0, u8::MAX], |pixel| {
                    [pixel[red], pixel[green], pixel[blue], u8::MAX]
                })
        })
    }
}

/// Makes a picture another size. Each new pixel is the middle of the old ones it covers, and
/// those that are hardly there count hardly.
pub(crate) fn shrink(from: Size, to: Size, pixel: impl Fn(usize, usize) -> [u8; BYTES]) -> Image {
    let covered = |index: u32, count: u32, length: u32| {
        let place = |index: u32| u64::from(index) * u64::from(length) / u64::from(count.max(1));
        let (first, last) = (place(index), place(index + 1));
        let place = |value: u64| usize::try_from(value).unwrap_or(usize::MAX);
        place(first)..place(last.max(first + 1))
    };

    let mut rgba = Vec::with_capacity(to.width as usize * to.height as usize * BYTES);
    for y in 0..to.height {
        let lines = covered(y, to.height, from.height);
        for x in 0..to.width {
            let (mut sums, mut solid, mut count) = ([0_u64; 3], 0, 0);
            for (y, x) in lines
                .clone()
                .flat_map(|y| covered(x, to.width, from.width).map(move |x| (y, x)))
            {
                let [colours @ .., here] = pixel(x, y);
                for (sum, colour) in sums.iter_mut().zip(colours) {
                    *sum += u64::from(colour) * u64::from(here);
                }
                solid += u64::from(here);
                count += 1;
            }
            let middle = |sum: u64, count: u64| {
                u8::try_from((sum + count / 2) / count.max(1)).unwrap_or(u8::MAX)
            };
            rgba.extend(sums.map(|sum| middle(sum, solid)));
            rgba.push(middle(solid, count));
        }
    }
    Image { size: to, rgba }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const RED: [u8; 3] = [255, 0, 0];

    fn bytes(order: Order, [red, green, blue]: [u8; 3]) -> [u8; 4] {
        match order {
            Order::Bgrx => [blue, green, red, 7],
            Order::Rgbx => [red, green, blue, 7],
        }
    }

    /// A picture of one colour, with something else after each line.
    fn filled(order: Order, size: Size, colour: [u8; 3]) -> Vec<u8> {
        let line = [bytes(order, colour).repeat(size.width as usize), vec![9; 8]].concat();
        line.repeat(size.height as usize)
    }

    #[rstest]
    fn a_colour_is_written_as_in_bt601(
        #[values(Order::Bgrx, Order::Rgbx)] order: Order,
        #[values(
            (RED, [81, 90, 240]),
            ([0, 255, 0], [145, 54, 34]),
            ([0, 0, 255], [41, 240, 110]),
            ([255; 3], [235, 128, 128]),
            ([0; 3], [16, 128, 128]),
        )]
        colour: ([u8; 3], [u8; 3]),
    ) {
        let size = Size::new(7, 5);
        let bytes = filled(order, size, colour.0);
        let pixels = Pixels {
            bytes: &bytes,
            stride: 7 * BYTES + 8,
            size,
            order,
        };
        let picture = pixels.picture(size.even());

        assert_eq!(picture.size(), Size::new(6, 4));
        let planes = picture.planes().unwrap();
        for (plane, meant) in [planes.y, planes.u, planes.v].into_iter().zip(colour.1) {
            assert!(
                plane.iter().all(|value| value.abs_diff(meant) <= 1),
                "{plane:?} instead of {meant}"
            );
        }
    }

    #[test]
    fn a_picture_can_become_smaller() {
        let size = Size::new(8, 8);
        let bytes = filled(Order::Bgrx, size, RED);
        let pixels = Pixels {
            bytes: &bytes,
            stride: 8 * BYTES + 8,
            size,
            order: Order::Bgrx,
        };

        assert_eq!(pixels.picture(Size::new(4, 2)).size(), Size::new(4, 2));
        let image = pixels.image(Size::new(2, 2));
        assert_eq!(image.size, Size::new(2, 2));
        assert_eq!(image.rgba, [255, 0, 0, 255].repeat(4));
    }

    #[test]
    fn a_picture_that_is_shorter_than_it_says_is_black_where_it_ends() {
        let pixels = Pixels {
            bytes: &[255; 32],
            stride: 16,
            size: Size::new(4, 4),
            order: Order::Bgrx,
        };
        let picture = pixels.picture(Size::new(4, 4));

        let light = picture.planes().unwrap().y;
        assert_eq!((light[0], light[15]), (235, 16));
        assert_eq!(pixels.image(Size::new(4, 4)).rgba[60..], [0, 0, 0, 255]);
    }

    #[test]
    fn what_is_not_there_does_not_make_an_icon_darker() {
        let pixels = [[200, 100, 50, 255], [0, 0, 0, 0]];
        let image = shrink(Size::new(2, 1), Size::new(1, 1), |x, _| pixels[x]);

        assert_eq!(image.rgba, [200, 100, 50, 128]);
    }
}
