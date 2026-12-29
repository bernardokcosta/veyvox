//! Pictures of phones: the colours have a plane of their own each, or are in turn, and a camera
//! is built in as there was room for it.

use yuv::{RotationMode, rotate_plane};

use crate::{MemoryPicture, Size};

/// One plane of a picture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plane<'a> {
    pub(crate) bytes: &'a [u8],
    /// Bytes from one line to the next.
    pub(crate) stride: usize,
    /// Bytes from one pixel to the next.
    pub(crate) step: usize,
}

impl Plane<'_> {
    fn copy_to(self, to: &mut [u8], to_stride: usize, size: Size) {
        let width = size.width as usize;
        let lines = self.bytes.chunks(self.stride.max(1));
        let lines = lines.zip(to.chunks_mut(to_stride.max(1)));
        for (from, to) in lines.take(size.height as usize) {
            if self.step == 1 {
                let width = width.min(from.len());
                to[..width].copy_from_slice(&from[..width]);
            } else {
                let pixels = from.iter().step_by(self.step);
                for (to, from) in to[..width].iter_mut().zip(pixels) {
                    *to = *from;
                }
            }
        }
    }
}

/// Which way a picture has to be turned to stand upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    None,
    Right,
    Half,
    Left,
}

impl Turn {
    /// To the right, in degrees.
    pub(crate) const fn of(degrees: u32) -> Self {
        match degrees % 360 {
            90 => Self::Right,
            180 => Self::Half,
            270 => Self::Left,
            _ => Self::None,
        }
    }

    /// How large a picture is after it.
    pub(crate) const fn size(self, size: Size) -> Size {
        match self {
            Self::None | Self::Half => size,
            Self::Right | Self::Left => Size::new(size.height, size.width),
        }
    }

    const fn mode(self) -> Option<RotationMode> {
        match self {
            Self::None => None,
            // The names are for the other direction.
            Self::Right => Some(RotationMode::Rotate270),
            Self::Half => Some(RotationMode::Rotate180),
            Self::Left => Some(RotationMode::Rotate90),
        }
    }
}

/// Copies a picture, upright. Sides have to be even.
pub(crate) fn picture(planes: [Plane<'_>; 3], size: Size, turn: Turn) -> MemoryPicture {
    let mut upright = MemoryPicture::new(turn.size(size));
    let Some(mode) = turn.mode() else {
        let to = upright.planes_mut();
        let [light, blue, red] = planes;
        light.copy_to(to.y, to.y_stride, size);
        blue.copy_to(to.u, to.uv_stride, size.colours());
        red.copy_to(to.v, to.uv_stride, size.colours());
        return upright;
    };

    let to = upright.planes_mut();
    let to = [
        (to.y, to.y_stride),
        (to.u, to.uv_stride),
        (to.v, to.uv_stride),
    ];
    let sizes = [size, size.colours(), size.colours()];
    for ((plane, (to, to_stride)), size) in planes.into_iter().zip(to).zip(sizes) {
        let (width, height) = (size.width as usize, size.height as usize);
        let close;
        // Many cameras leave out what is after the last line, and this needs it.
        let is_whole = plane.bytes.len() >= plane.stride * height;
        let (bytes, stride) = if plane.step == 1 && is_whole {
            (plane.bytes, plane.stride)
        } else {
            let mut copy = vec![0; width * height];
            plane.copy_to(&mut copy, width, size);
            close = copy;
            (&close[..], width)
        };
        if let Err(error) = rotate_plane(bytes, stride, to, to_stride, width, height, mode) {
            tracing::warn!(%error, "a picture stays black");
        }
    }
    upright
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::Picture as _;

    /// Two lines of four pixels, with the colours in turn, as most phones have them.
    #[rstest]
    #[case::upright(0, &[1, 2, 3, 4, 5, 6, 7, 8], &[10, 11], &[20, 21])]
    #[case::to_the_right(90, &[5, 1, 6, 2, 7, 3, 8, 4], &[10, 11], &[20, 21])]
    #[case::upside_down(180, &[8, 7, 6, 5, 4, 3, 2, 1], &[11, 10], &[21, 20])]
    #[case::to_the_left(270, &[4, 8, 3, 7, 2, 6, 1, 5], &[11, 10], &[21, 20])]
    fn a_picture_stands_upright(
        #[case] degrees: u32,
        #[case] light: &[u8],
        #[case] blue: &[u8],
        #[case] red: &[u8],
    ) {
        let colours = [10, 20, 11, 21];
        let planes = [
            Plane {
                bytes: &[1, 2, 3, 4, 0, 5, 6, 7, 8],
                stride: 5,
                step: 1,
            },
            Plane {
                bytes: &colours,
                stride: 4,
                step: 2,
            },
            Plane {
                bytes: &colours[1..],
                stride: 4,
                step: 2,
            },
        ];
        let picture = picture(planes, Size::new(4, 2), Turn::of(degrees));

        let planes = picture.planes().unwrap();
        assert_eq!((planes.y, planes.u, planes.v), (light, blue, red));
    }
}
