//! Brings what cameras give to three planes.

use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

use crate::{
    MemoryPicture, PlanesMut, Size,
    nv12::{Joined, separate},
};

/// What a camera can give that this reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Brightness and colour in turns, with colour for each line.
    Yuyv,
    /// All of the brightness, and then the colour.
    Nv12,
    /// A photo for each picture.
    Jpeg,
}

impl Kind {
    pub(super) fn of(format: [u8; 4]) -> Option<Self> {
        match &format {
            b"YUYV" => Some(Self::Yuyv),
            b"NV12" => Some(Self::Nv12),
            b"MJPG" | b"JPEG" => Some(Self::Jpeg),
            _ => None,
        }
    }
}

/// How the pictures of a camera are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) kind: Kind,
    pub(super) size: Size,
    /// Bytes from one line to the next.
    pub(super) stride: usize,
    /// Black is 0 and white 255. Usually they are 16 and 235.
    pub(super) is_full: bool,
}

impl Layout {
    /// Reads a picture. `None` if it is not one, as the first ones of some cameras.
    pub(super) fn read(&self, bytes: &[u8]) -> Option<MemoryPicture> {
        let mut picture = MemoryPicture::new(self.size);
        let mut planes = picture.planes_mut();
        let mut is_full = self.is_full;
        match self.kind {
            Kind::Yuyv => self.read_yuyv(bytes, &mut planes)?,
            Kind::Nv12 => {
                let length = self.stride * self.size.height as usize;
                let (y, uv) = bytes.split_at_checked(length)?;
                let from = Joined {
                    y,
                    uv,
                    y_stride: self.stride,
                    uv_stride: self.stride,
                };
                separate(from, &mut planes, self.size);
            }
            Kind::Jpeg => {
                self.read_jpeg(bytes, &mut planes)?;
                // Photos always are.
                is_full = true;
            }
        }
        if is_full {
            narrow(&mut planes);
        }
        Some(picture)
    }

    fn read_yuyv(&self, bytes: &[u8], to: &mut PlanesMut<'_>) -> Option<()> {
        let height = self.size.height as usize;
        if self.stride == 0 || bytes.len() < self.stride * height {
            return None;
        }
        let colours =
            to.u.chunks_mut(to.uv_stride)
                .zip(to.v.chunks_mut(to.uv_stride));
        let pairs = bytes[..self.stride * height].chunks(2 * self.stride);
        let pairs = pairs.zip(to.y.chunks_mut(2 * to.y_stride)).zip(colours);
        for ((lines, light), (u, v)) in pairs {
            for (from, to) in lines.chunks(self.stride).zip(light.chunks_mut(to.y_stride)) {
                for (pixels, to) in from.as_chunks::<4>().0.iter().zip(to.chunks_mut(2)) {
                    for (to, light) in to.iter_mut().zip([pixels[0], pixels[2]]) {
                        *to = light;
                    }
                }
            }

            let (above, below) = lines.split_at(self.stride);
            // A last line alone has its own colour.
            let below = if below.is_empty() { above } else { below };
            let blocks = above.as_chunks::<4>().0.iter();
            let blocks = blocks.zip(below.as_chunks::<4>().0);
            for (((above, below), u), v) in blocks.zip(u).zip(v) {
                *u = above[1].midpoint(below[1]);
                *v = above[3].midpoint(below[3]);
            }
        }
        Some(())
    }

    fn read_jpeg(&self, bytes: &[u8], to: &mut PlanesMut<'_>) -> Option<()> {
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::YCbCr);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        decoder.decode_headers().ok()?;
        let is_grey = decoder.input_colorspace() == Some(ColorSpace::Luma);
        if is_grey {
            decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::Luma));
        }
        let size = decoder.dimensions()?;
        if size != (self.size.width as usize, self.size.height as usize) {
            return None;
        }
        let pixels = decoder.decode().ok()?;
        if is_grey {
            to.y.copy_from_slice(pixels.get(..to.y.len())?);
        } else {
            pixels_to_planes(pixels.as_chunks().0, to);
        }
        Some(())
    }
}

/// Splits pixels that each have their own colour, which is more than is needed.
fn pixels_to_planes(pixels: &[[u8; 3]], to: &mut PlanesMut<'_>) {
    for (to, pixel) in to.y.iter_mut().zip(pixels) {
        *to = pixel[0];
    }
    let colours =
        to.u.chunks_mut(to.uv_stride)
            .zip(to.v.chunks_mut(to.uv_stride));
    for (lines, (u, v)) in pixels.chunks(2 * to.y_stride).zip(colours) {
        let (above, below) = lines.split_at(to.y_stride.min(lines.len()));
        let below = if below.is_empty() { above } else { below };
        let blocks = above.chunks(2).zip(below.chunks(2));
        for (((above, below), u), v) in blocks.zip(u).zip(v) {
            let middle = |colour: usize| {
                let all = above.iter().chain(below);
                let sum: usize = all.map(|pixel| usize::from(pixel[colour])).sum();
                let count = above.len() + below.len();
                u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX)
            };
            (*u, *v) = (middle(1), middle(2));
        }
    }
}

/// From numbers between 0 and 255 to those that pictures in memory have.
fn narrow(planes: &mut PlanesMut<'_>) {
    let table = |from: u32, least: u32| {
        std::array::from_fn::<u8, 256, _>(|value| {
            let value = u32::try_from(value).unwrap_or_default() * from;
            u8::try_from(least + (value + 127) / 255).unwrap_or(u8::MAX)
        })
    };
    let (light, colour) = (table(219, 16), table(224, 16));
    for value in planes.y.iter_mut() {
        *value = light[usize::from(*value)];
    }
    for value in planes.u.iter_mut().chain(planes.v.iter_mut()) {
        *value = colour[usize::from(*value)];
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::Picture as _;

    fn layout(kind: Kind, width: u32, height: u32, stride: usize) -> Layout {
        Layout {
            kind,
            size: Size::new(width, height),
            stride,
            is_full: false,
        }
    }

    #[test]
    fn colour_of_two_lines_becomes_one() {
        let bytes = [
            1, 100, 2, 200, 3, 110, 4, 210, 0, 0, //
            5, 102, 6, 204, 7, 112, 8, 214, 0, 0,
        ];
        let picture = layout(Kind::Yuyv, 4, 2, 10).read(&bytes).unwrap();

        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!((planes.u, planes.v), (&[101, 111][..], &[202, 212][..]));
    }

    #[test]
    fn brightness_and_colour_can_be_apart() {
        let bytes = [1, 2, 0, 3, 4, 0, 100, 200, 0];
        let picture = layout(Kind::Nv12, 2, 2, 3).read(&bytes).unwrap();

        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [1, 2, 3, 4]);
        assert_eq!((planes.u, planes.v), (&[100][..], &[200][..]));
    }

    #[test]
    fn a_camera_with_all_numbers_gets_those_of_television() {
        let mut layout = layout(Kind::Nv12, 2, 2, 2);
        layout.is_full = true;
        let picture = layout.read(&[0, 255, 128, 64, 0, 255]).unwrap();

        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [16, 235, 126, 71]);
        assert_eq!((planes.u, planes.v), (&[16][..], &[240][..]));
    }

    #[rstest]
    #[case::yuyv(Kind::Yuyv)]
    #[case::nv12(Kind::Nv12)]
    #[case::jpeg(Kind::Jpeg)]
    fn a_picture_that_is_cut_off_is_none(#[case] kind: Kind) {
        assert!(layout(kind, 64, 64, 64).read(&[0xff, 0xd8, 0xff]).is_none());
    }

    #[test]
    fn a_format_nobody_reads_is_none() {
        assert_eq!(Kind::of(*b"H264"), None);
        assert_eq!(Kind::of(*b"MJPG"), Some(Kind::Jpeg));
    }

    /// A photo of 32 by 16 pixels, the left half of which is red and the right one blue.
    const PHOTO: &[u8] = include_bytes!("photo.jpg");

    #[test]
    fn a_photo_is_read_with_its_colours() {
        let picture = layout(Kind::Jpeg, 32, 16, 0).read(PHOTO).unwrap();

        let planes = picture.planes().unwrap();
        let at = |x: usize| [planes.y[x], planes.u[x / 2], planes.v[x / 2]];
        for (x, meant) in [(4, [81, 90, 240]), (28, [41, 240, 110])] {
            for (value, meant) in at(x).into_iter().zip(meant) {
                assert!(value.abs_diff(meant) <= 3, "{value} instead of {meant}");
            }
        }
    }

    #[test]
    fn a_photo_of_another_size_is_none() {
        assert!(layout(Kind::Jpeg, 64, 32, 0).read(PHOTO).is_none());
    }
}
