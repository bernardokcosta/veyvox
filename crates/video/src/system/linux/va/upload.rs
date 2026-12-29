//! Brings pictures from memory to the graphics card.

use std::{rc::Rc, sync::Arc};

use super::{
    abi::Id,
    display::{Display, Lent, Lines, Refused},
    headers::whole,
};
use crate::{
    MemoryPicture, Part, Picture, Planes, Size,
    matrix::{TO_BT709, brighter},
};

/// Between pictures of one size and a surface.
pub(super) struct Uploader {
    display: Rc<Display>,
    /// For drivers that do not let a surface be written to.
    image: Option<Lent>,
    size: Size,
    /// How much brighter each two pixels of a line become.
    lighter: Vec<i16>,
}

impl Uploader {
    pub(super) fn new(display: &Rc<Display>, size: Size) -> Self {
        Self {
            display: Rc::clone(display),
            image: None,
            size,
            lighter: vec![0; size.colours().width as usize],
        }
    }

    /// Copies a picture, in the size of the encoder and with the colours of high definition.
    pub(super) fn upload(
        &mut self,
        picture: &Arc<dyn Picture>,
        surface: Id,
    ) -> Result<(), Refused> {
        let own = picture.size();
        let picture = Arc::clone(picture).part(Part::all(own), self.size);
        let copy;
        let planes = if let Some(planes) = picture.planes() {
            planes
        } else {
            copy = MemoryPicture::copy_of(&*picture)
                .map_err(|error| Refused::new("a picture", error.to_string()))?;
            copy.planes()
                .ok_or_else(|| Refused::new("a picture", "it is not in memory"))?
        };
        let (size, lighter) = (self.size, &mut self.lighter);
        let write = |to: Lines<'_>| join(planes, to, size, lighter);
        let image = if let Some(image) = &self.image {
            image
        } else {
            match self.display.lent(surface, whole(size)) {
                Ok(lent) => return lent.write(write),
                Err(error) => tracing::debug!(%error, "pictures are copied once more"),
            }
            self.image.insert(self.display.image(whole(size))?)
        };
        image.write(write)?;
        image.copy_to(surface)
    }
}

/// Makes one plane of the two of colour. What is beyond the picture, up to whole blocks, looks
/// like its edge, so that it takes no bits.
fn join(from: Planes<'_>, to: Lines<'_>, size: Size, lighter: &mut [i16]) {
    let Lines {
        y,
        uv,
        y_stride,
        uv_stride,
    } = to;
    let (width, height) = (size.width as usize, size.height as usize);
    let last = size.colours().height.saturating_sub(1) as usize;
    let pairs = y.chunks_mut(2 * y_stride);
    let pairs = pairs.zip(uv.chunks_mut(uv_stride)).enumerate();
    for (row, (light, colour)) in pairs {
        let start = row.min(last) * from.uv_stride;
        let (u, v) = (&from.u[start..], &from.v[start..]);
        for (((pair, lighter), u), v) in colour
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&mut *lighter)
            .zip(u)
            .zip(v)
        {
            (pair[0], pair[1], *lighter) = TO_BT709.colour(*u, *v);
        }
        extend(colour, 2 * lighter.len(), 2);

        for (index, light) in light.chunks_mut(y_stride).enumerate() {
            let start = (2 * row + index).min(height - 1) * from.y_stride;
            let line = &from.y[start..start + width];
            for ((to, from), lighter) in light.chunks_mut(2).zip(line.chunks(2)).zip(&*lighter) {
                for (to, from) in to.iter_mut().zip(from) {
                    *to = brighter(*from, *lighter);
                }
            }
            extend(light, width, 1);
        }
    }
}

/// Fills the rest of a line with its last pixel.
fn extend(line: &mut [u8], length: usize, pixel: usize) {
    if let Some(start) = length.checked_sub(pixel)
        && length < line.len()
    {
        // At most a block of it is ever looked at.
        for at in length..line.len().min(length.next_multiple_of(16)) {
            line[at] = line[start + (at - length) % pixel];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_goes_to_whole_blocks_with_its_edge_all_around() {
        let size = Size::new(6, 2);
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        // Without colour, the brightness is the same both ways.
        planes
            .y
            .copy_from_slice(&[1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16]);
        let (mut y, mut uv) = (vec![0; 20 * 16], vec![0; 18 * 8]);
        let lines = Lines {
            y: &mut y,
            uv: &mut uv,
            y_stride: 20,
            uv_stride: 18,
        };
        join(picture.planes().unwrap(), lines, size, &mut [0; 3]);

        assert_eq!(y[..8], [1, 2, 3, 4, 5, 6, 6, 6]);
        assert_eq!(y[20..28], [11, 12, 13, 14, 15, 16, 16, 16]);
        assert_eq!(y[15 * 20..15 * 20 + 16], y[20..36]);
        assert!(uv.chunks(18).all(|line| line[..16] == [128; 16]));
    }

    #[test]
    fn colours_become_those_of_high_definition() {
        let size = Size::new(2, 2);
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        // Red.
        planes.y.fill(81);
        planes.u.fill(90);
        planes.v.fill(240);
        let (mut y, mut uv) = ([0; 4], [0; 2]);
        let lines = Lines {
            y: &mut y,
            uv: &mut uv,
            y_stride: 2,
            uv_stride: 2,
        };
        join(picture.planes().unwrap(), lines, size, &mut [0]);

        assert!(y.iter().all(|light| light.abs_diff(63) <= 1));
        assert!(uv[0].abs_diff(102) <= 1 && uv[1].abs_diff(240) <= 1);
    }
}
