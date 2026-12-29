//! Pictures through memory that two processes have.
//!
//! There is room for three. One is being written, one is being shown, and the third is the
//! newest that is complete. Whoever is done with theirs swaps it with the third, so nobody
//! waits and nobody sees half a picture.

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use yuv::{YuvPlanarImage, YuvRange, YuvStandardMatrix, yuv420_to_bgra};

use super::pages::Pages;
use crate::{MemoryPicture, Part, Picture, Problem, Size};

const BYTES: usize = 4;
/// How many pictures there is room for.
const PLACES: usize = 3;
/// What comes before the pictures, a whole page for simplicity.
const HEAD: usize = 4096;
/// Says that the third place has a picture nobody has seen.
const NEW: u32 = 0b100;
const INDEX: u32 = 0b011;

fn picture_length(size: Size) -> usize {
    size.width as usize * size.height as usize * BYTES
}

fn length(size: Size) -> usize {
    HEAD + PLACES * picture_length(size)
}

/// Which place is the third one. The memory begins as zeros, so the other two begin with
/// others.
fn third(pages: &Pages) -> &AtomicU32 {
    pages.number()
}

/// Gives a place away for the third one.
fn swap(pages: &Pages, own: u32, news: u32) -> u32 {
    let old = third(pages).swap(own | news, Ordering::AcqRel);
    // The other process could write anything there.
    (old & INDEX).min(2)
}

/// The process that has the pictures.
pub(super) struct Writer {
    pages: Pages,
    size: Size,
    own: u32,
}

impl Writer {
    pub(super) fn new(size: Size) -> Result<Self, Problem> {
        Ok(Self {
            pages: Pages::create(length(size))?,
            size,
            own: 1,
        })
    }

    pub(super) fn name(&self) -> &str {
        self.pages.name()
    }

    pub(super) fn show(&mut self, picture: &Arc<dyn Picture>) -> Result<(), Problem> {
        let picture = if picture.size() == self.size {
            Arc::clone(picture)
        } else {
            Arc::clone(picture).part(Part::all(picture.size()), self.size)
        };
        let copy;
        let planes = if let Some(planes) = picture.planes() {
            planes
        } else {
            copy = MemoryPicture::copy_of(&*picture).map_err(|_| Problem::Failed)?;
            copy.planes().ok_or(Problem::Failed)?
        };

        let side = |value: usize| u32::try_from(value).unwrap_or_default();
        let image = YuvPlanarImage {
            y_plane: planes.y,
            y_stride: side(planes.y_stride),
            u_plane: planes.u,
            u_stride: side(planes.uv_stride),
            v_plane: planes.v,
            v_stride: side(planes.uv_stride),
            width: self.size.width,
            height: self.size.height,
        };
        let stride = self.size.width * side(BYTES);
        yuv420_to_bgra(
            &image,
            self.next(),
            stride,
            YuvRange::Limited,
            YuvStandardMatrix::Bt601,
        )
        .map_err(|error| {
            tracing::warn!(%error, "a picture cannot be shown");
            Problem::Failed
        })?;
        self.give();
        Ok(())
    }

    /// Room for the next picture, with whatever was there before.
    pub(super) fn next(&mut self) -> &mut [u8] {
        let length = picture_length(self.size);
        let start = HEAD + self.own as usize * length;
        self.pages.part_mut(start, length)
    }

    /// Shows what was written to it.
    pub(super) fn give(&mut self) {
        self.own = swap(&self.pages, self.own, NEW);
    }
}

/// The process that shows them.
pub(super) struct Reader {
    pages: Pages,
    size: Size,
    own: u32,
    has_picture: bool,
}

impl Reader {
    pub(super) fn open(name: &str, size: Size) -> Result<Self, Problem> {
        Ok(Self {
            pages: Pages::open(name, length(size))?,
            size,
            own: 2,
            has_picture: false,
        })
    }

    pub(super) fn take(&mut self) -> Option<&[u8]> {
        if third(&self.pages).load(Ordering::Acquire) & NEW != 0 {
            self.own = swap(&self.pages, self.own, 0);
            self.has_picture = true;
        }
        let length = picture_length(self.size);
        self.has_picture
            .then(|| self.pages.part(HEAD + self.own as usize * length, length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size::new(34, 18);

    fn grey(level: u8) -> Arc<dyn Picture> {
        let mut picture = MemoryPicture::new(SIZE);
        let planes = picture.planes_mut();
        planes.y.fill(level);
        planes.u.fill(128);
        planes.v.fill(128);
        Arc::new(picture)
    }

    fn both() -> (Writer, Reader) {
        let writer = Writer::new(SIZE).unwrap();
        let reader = Reader::open(writer.name(), SIZE).unwrap();
        (writer, reader)
    }

    #[test]
    fn there_is_nothing_before_the_first_picture() {
        assert_eq!(both().1.take(), None);
    }

    #[test]
    fn the_newest_picture_is_shown_and_stays() {
        let (mut writer, mut reader) = both();
        for level in [16, 100, 235] {
            writer.show(&grey(level)).unwrap();
        }

        for _ in 0..2 {
            let shown = reader.take().unwrap();
            assert_eq!(shown.len(), 34 * 18 * 4);
            assert!(shown.iter().all(|value| *value >= 254), "{:?}", &shown[..8]);
        }
    }

    #[test]
    fn a_picture_that_is_shown_is_not_written_to() {
        let (mut writer, mut reader) = both();
        writer.show(&grey(16)).unwrap();
        let before = reader.take().unwrap().as_ptr();
        for _ in 0..5 {
            writer.show(&grey(235)).unwrap();
        }

        let length = picture_length(SIZE);
        let own = reader
            .pages
            .part(HEAD + reader.own as usize * length, length);
        assert_eq!(own.as_ptr(), before);
        assert_eq!(own[0], 0);
        assert!(reader.take().unwrap()[0] >= 254);
    }

    #[test]
    fn a_place_that_does_not_exist_is_missing() {
        let opened = Reader::open("veyvox-nothing", SIZE);
        assert_eq!(opened.err(), Some(Problem::Missing));
    }

    #[test]
    fn a_smaller_place_than_was_said_is_refused() {
        let writer = Writer::new(SIZE).unwrap();
        let opened = Reader::open(writer.name(), Size::new(1920, 1080));
        assert!(opened.is_err());
    }
}
