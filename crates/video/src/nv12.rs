//! Pictures whose two planes of colour are one, as cameras and graphics cards have them.

use crate::{PlanesMut, Size};

/// Such a picture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Joined<'a> {
    pub(crate) y: &'a [u8],
    pub(crate) uv: &'a [u8],
    pub(crate) y_stride: usize,
    pub(crate) uv_stride: usize,
}

/// Copies it to three planes. Lines that are not there are left out.
pub(crate) fn separate(from: Joined<'_>, to: &mut PlanesMut<'_>, size: Size) {
    let (width, colours) = (size.width as usize, size.colours());
    let lines = from.y.chunks(from.y_stride.max(1));
    let lines = lines.zip(to.y.chunks_mut(to.y_stride.max(1)));
    for (from, to) in lines.take(size.height as usize) {
        let width = width.min(from.len());
        to[..width].copy_from_slice(&from[..width]);
    }

    let to =
        to.u.chunks_mut(to.uv_stride.max(1))
            .zip(to.v.chunks_mut(to.uv_stride.max(1)));
    let lines = from.uv.chunks(from.uv_stride.max(1)).zip(to);
    for (from, (u, v)) in lines.take(colours.height as usize) {
        let pixels = from.as_chunks::<2>().0.iter().take(colours.width as usize);
        for ((pair, u), v) in pixels.zip(u).zip(v) {
            (*u, *v) = (pair[0], pair[1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemoryPicture, Picture as _};

    #[test]
    fn each_plane_gets_its_part_and_not_what_is_after_the_lines() {
        let from = Joined {
            y: &[1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0],
            uv: &[10, 20, 11, 21, 0, 12, 22, 13, 23, 0],
            y_stride: 4,
            uv_stride: 5,
        };
        let size = Size::new(3, 3);
        let mut picture = MemoryPicture::new(size);
        separate(from, &mut picture.planes_mut(), size);

        let planes = picture.planes().unwrap();
        assert_eq!(planes.y, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(
            (planes.u, planes.v),
            (&[10, 11, 12, 13][..], &[20, 21, 22, 23][..])
        );
    }

    #[test]
    fn a_picture_that_was_cut_off_is_as_far_as_it_goes() {
        let from = Joined {
            y: &[1, 2, 3],
            uv: &[],
            y_stride: 2,
            uv_stride: 2,
        };
        let size = Size::new(2, 2);
        let mut picture = MemoryPicture::new(size);
        separate(from, &mut picture.planes_mut(), size);

        assert_eq!(picture.planes().unwrap().y, [1, 2, 3, 16]);
    }
}
