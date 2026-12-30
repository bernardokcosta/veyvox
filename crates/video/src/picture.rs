//! A picture, wherever it is.

use std::{any::Any, sync::Arc};

/// How large something is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// A size of these two sides.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Whether there is nothing of it.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// The next smaller size whose sides are even, as codecs need them, but not nothing.
    #[must_use]
    pub const fn even(self) -> Self {
        const fn even(side: u32) -> u32 {
            if side < 2 { 2 } else { side & !1 }
        }
        Self::new(even(self.width), even(self.height))
    }

    /// The size of the colours, which have half as many pixels each way.
    #[must_use]
    pub const fn colours(self) -> Self {
        Self::new(self.width.div_ceil(2), self.height.div_ceil(2))
    }

    /// The largest size of the same shape that fits into another, never larger than this.
    #[must_use]
    pub fn fit_into(self, most: Self) -> Self {
        let scale = (f64::from(most.width) / f64::from(self.width.max(1)))
            .min(f64::from(most.height) / f64::from(self.height.max(1)));
        if scale >= 1.0 {
            return self;
        }
        Self::new(scaled(self.width, scale), scaled(self.height, scale))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "less than the side, which is a u32"
)]
fn scaled(side: u32, scale: f64) -> u32 {
    (f64::from(side) * scale).round() as u32
}

/// A part of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Part {
    pub x: u32,
    pub y: u32,
    pub size: Size,
}

impl Part {
    /// All of it.
    #[must_use]
    pub const fn all(size: Size) -> Self {
        Self { x: 0, y: 0, size }
    }

    /// Where a part of this is, if this is shown in another size.
    #[must_use]
    pub fn within(self, shown: Size, part: Self) -> Self {
        let place = |value: u32, own: u32, shown: u32| {
            let place = u64::from(value) * u64::from(own) / u64::from(shown.max(1));
            u32::try_from(place).unwrap_or(own).min(own)
        };
        let (left, right) = (part.x, part.x + part.size.width);
        let (top, bottom) = (part.y, part.y + part.size.height);
        let (own, x) = (self.size, place(left, self.size.width, shown.width));
        let y = place(top, own.height, shown.height);
        Self {
            x: self.x + x,
            y: self.y + y,
            size: Size::new(
                (place(right, own.width, shown.width) - x).max(1),
                (place(bottom, own.height, shown.height) - y).max(1),
            ),
        }
    }
}

/// A picture in memory as codecs take it: brightness for each pixel, and two planes of
/// colour with half as many pixels each way. The numbers mean what they do in BT.601, which
/// is what WebRTC and every browser take them for.
#[derive(Debug, Clone, Copy)]
#[expect(missing_docs, reason = "the names of the planes")]
pub struct Planes<'a> {
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    /// Bytes from one line to the next.
    pub y_stride: usize,
    pub uv_stride: usize,
}

/// The same, to write to.
#[derive(Debug)]
#[expect(missing_docs, reason = "the names of the planes")]
pub struct PlanesMut<'a> {
    pub y: &'a mut [u8],
    pub u: &'a mut [u8],
    pub v: &'a mut [u8],
    pub y_stride: usize,
    pub uv_stride: usize,
}

/// The card or the memory a picture is in does not give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a picture cannot be read")]
pub struct Unreadable;

/// A picture. Whoever knows where it was made can find out what it is with
/// [`Self::as_any`], everybody else can have it in memory.
pub trait Picture: Any + Send + Sync {
    /// How large it is.
    fn size(&self) -> Size;

    /// Its planes, if it is in memory.
    fn planes(&self) -> Option<Planes<'_>> {
        None
    }

    /// Copies it to memory that has room for exactly it.
    ///
    /// # Errors
    ///
    /// If it is gone, for example with the graphics card.
    fn write_to(&self, planes: PlanesMut<'_>) -> Result<(), Unreadable>;

    /// A part of it in another size. Costs nothing before it is used, where that is possible.
    fn part(self: Arc<Self>, part: Part, size: Size) -> Arc<dyn Picture>;

    /// For whoever knows what it is.
    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync>;
}

/// A picture in memory of this program.
#[derive(Debug, Clone)]
pub struct MemoryPicture {
    size: Size,
    bytes: Vec<u8>,
}

/// What black is in the planes of colour.
const NO_COLOUR: u8 = 128;
/// What black is in the plane of brightness.
const BLACK: u8 = 16;

impl MemoryPicture {
    /// A black one.
    #[must_use]
    pub fn new(size: Size) -> Self {
        let (light, colour) = Self::lengths(size);
        let mut bytes = vec![BLACK; light + 2 * colour];
        bytes[light..].fill(NO_COLOUR);
        Self { size, bytes }
    }

    fn lengths(size: Size) -> (usize, usize) {
        let colours = size.colours();
        (
            size.width as usize * size.height as usize,
            colours.width as usize * colours.height as usize,
        )
    }

    /// Copies another picture.
    ///
    /// # Errors
    ///
    /// If it cannot be read.
    pub fn copy_of(picture: &dyn Picture) -> Result<Self, Unreadable> {
        let mut copy = Self::new(picture.size());
        picture.write_to(copy.planes_mut())?;
        Ok(copy)
    }

    /// Its planes, to write to.
    pub fn planes_mut(&mut self) -> PlanesMut<'_> {
        let (light, colour) = Self::lengths(self.size);
        let (y, rest) = self.bytes.split_at_mut(light);
        let (u, v) = rest.split_at_mut(colour);
        PlanesMut {
            y,
            u,
            v,
            y_stride: self.size.width as usize,
            uv_stride: self.size.colours().width as usize,
        }
    }
}

impl Picture for MemoryPicture {
    fn size(&self) -> Size {
        self.size
    }

    fn planes(&self) -> Option<Planes<'_>> {
        let (light, colour) = Self::lengths(self.size);
        let (y, rest) = self.bytes.split_at(light);
        let (u, v) = rest.split_at(colour);
        Some(Planes {
            y,
            u,
            v,
            y_stride: self.size.width as usize,
            uv_stride: self.size.colours().width as usize,
        })
    }

    fn write_to(&self, planes: PlanesMut<'_>) -> Result<(), Unreadable> {
        let own = self.planes().ok_or(Unreadable)?;
        copy_planes(own, planes, self.size);
        Ok(())
    }

    fn part(self: Arc<Self>, part: Part, size: Size) -> Arc<dyn Picture> {
        if part == Part::all(self.size) && size == self.size {
            return self;
        }

        let mut smaller = Self::new(size);
        if let Some(planes) = self.planes() {
            scale(planes, part, smaller.planes_mut(), size);
        }
        Arc::new(smaller)
    }

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

/// Copies planes, line by line.
#[expect(
    clippy::needless_pass_by_value,
    reason = "it is a loan, and nobody writes to it afterwards"
)]
pub fn copy_planes(from: Planes<'_>, to: PlanesMut<'_>, size: Size) {
    let colours = size.colours();
    copy_plane((from.y, from.y_stride), (to.y, to.y_stride), size);
    copy_plane((from.u, from.uv_stride), (to.u, to.uv_stride), colours);
    copy_plane((from.v, from.uv_stride), (to.v, to.uv_stride), colours);
}

fn copy_plane(
    (from, from_stride): (&[u8], usize),
    (to, to_stride): (&mut [u8], usize),
    size: Size,
) {
    let width = size.width as usize;
    let lines = from
        .chunks(from_stride.max(1))
        .zip(to.chunks_mut(to_stride.max(1)));
    for (from, to) in lines.take(size.height as usize) {
        to[..width].copy_from_slice(&from[..width]);
    }
}

/// Makes a part of a picture another size. Each new pixel is the middle of the old ones it
/// covers, so that a much smaller picture does not flicker.
#[expect(
    clippy::needless_pass_by_value,
    reason = "it is a loan, and nobody writes to it afterwards"
)]
pub fn scale(from: Planes<'_>, part: Part, to: PlanesMut<'_>, size: Size) {
    let colours = Part {
        x: part.x / 2,
        y: part.y / 2,
        size: part.size.colours(),
    };
    let half = size.colours();
    scale_plane((from.y, from.y_stride), part, (to.y, to.y_stride), size);
    scale_plane(
        (from.u, from.uv_stride),
        colours,
        (to.u, to.uv_stride),
        half,
    );
    scale_plane(
        (from.v, from.uv_stride),
        colours,
        (to.v, to.uv_stride),
        half,
    );
}

fn scale_plane(
    (from, from_stride): (&[u8], usize),
    part: Part,
    (to, to_stride): (&mut [u8], usize),
    size: Size,
) {
    if size.is_empty() || part.size.is_empty() {
        return;
    }

    let columns: Vec<(usize, usize)> = (0..size.width)
        .map(|x| covered(x, size.width, part.x, part.size.width))
        .collect();
    let lines = to.chunks_mut(to_stride.max(1)).zip(0..size.height);
    for (line, y) in lines {
        let (top, bottom) = covered(y, size.height, part.y, part.size.height);
        for (pixel, &(left, right)) in line.iter_mut().zip(&columns) {
            let sum: u32 = (top..bottom)
                .flat_map(|y| &from[y * from_stride + left..y * from_stride + right])
                .map(|&value| u32::from(value))
                .sum();
            let count = u32::try_from((bottom - top) * (right - left)).unwrap_or(1);
            *pixel = u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX);
        }
    }
}

/// Which old pixels a new one covers, at least one.
fn covered(index: u32, count: u32, start: u32, length: u32) -> (usize, usize) {
    let place = |index: u32| {
        usize::try_from(u64::from(index) * u64::from(length) / u64::from(count))
            .unwrap_or(usize::MAX)
    };
    let (first, last) = (place(index), place(index + 1));
    let start = start as usize;
    (start + first, start + last.max(first + 1))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// A picture that is brighter to the right.
    fn slope(size: Size) -> Arc<MemoryPicture> {
        let mut picture = MemoryPicture::new(size);
        for line in picture.planes_mut().y.chunks_mut(size.width as usize) {
            for (pixel, value) in line.iter_mut().zip(0_u8..) {
                *pixel = value * 10;
            }
        }
        Arc::new(picture)
    }

    #[rstest]
    #[case::fits((800, 600), (1920, 1080), (800, 600))]
    #[case::too_wide((3840, 1080), (1920, 1080), (1920, 540))]
    #[case::too_high((1080, 1920), (1920, 1080), (608, 1080))]
    fn a_size_keeps_its_shape(
        #[case] size: (u32, u32),
        #[case] most: (u32, u32),
        #[case] fitting: (u32, u32),
    ) {
        assert_eq!(
            Size::new(size.0, size.1).fit_into(Size::new(most.0, most.1)),
            Size::new(fitting.0, fitting.1)
        );
    }

    #[test]
    fn sides_become_even_but_not_nothing() {
        assert_eq!(Size::new(641, 1).even(), Size::new(640, 2));
    }

    #[test]
    fn a_smaller_picture_has_the_middle_of_the_larger_one() {
        let small = slope(Size::new(4, 2)).part(Part::all(Size::new(4, 2)), Size::new(2, 1));

        assert_eq!(small.size(), Size::new(2, 1));
        assert_eq!(small.planes().unwrap().y, [5, 25]);
    }

    #[rstest]
    #[case::the_same((0, 0, 100, 50), (0, 0, 100, 50), (10, 20, 200, 100))]
    #[case::the_right_half((50, 0, 50, 50), (0, 0, 100, 50), (110, 20, 100, 100))]
    #[case::hardly_anything((99, 49, 0, 0), (0, 0, 100, 50), (208, 118, 1, 1))]
    fn a_part_of_a_part_is_where_it_was(
        #[case] part: (u32, u32, u32, u32),
        #[case] shown: (u32, u32, u32, u32),
        #[case] place: (u32, u32, u32, u32),
    ) {
        let made = |(x, y, width, height)| Part {
            x,
            y,
            size: Size::new(width, height),
        };
        let whole = made((10, 20, 200, 100));

        assert_eq!(whole.within(made(shown).size, made(part)), made(place));
    }

    #[test]
    fn a_part_can_be_larger_than_it_was() {
        let part = Part {
            x: 2,
            y: 0,
            size: Size::new(2, 2),
        };
        let large = slope(Size::new(4, 2)).part(part, Size::new(4, 2));

        assert_eq!(large.planes().unwrap().y[..4], [20, 20, 30, 30]);
    }

    #[test]
    fn the_same_part_in_the_same_size_is_the_same_picture() {
        let picture = slope(Size::new(4, 2));
        let same = Arc::clone(&picture).part(Part::all(picture.size), picture.size);

        assert!(std::ptr::addr_eq(Arc::as_ptr(&picture), Arc::as_ptr(&same)));
    }

    #[test]
    fn an_odd_picture_has_colour_for_its_last_pixels() {
        let picture = slope(Size::new(5, 3));
        let copy = MemoryPicture::copy_of(&*picture).unwrap();

        assert_eq!(copy.planes().unwrap().u.len(), 6);
        assert_eq!(copy.bytes, picture.bytes);
    }
}
