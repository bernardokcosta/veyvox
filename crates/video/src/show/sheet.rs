//! Pages that an engine for them paints, for another process.
//!
//! The engine paints a page and, above it, what a field with a list opens. Whoever looks sees
//! one picture.

use std::ffi::c_void;

use super::{Kept, Place, Way, memory::Writer};
use crate::{Problem, Size, system};

const BYTES: usize = 4;

/// What was painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    /// The whole page.
    Page,
    /// The list that is open above it.
    Popup,
}

/// Where something is on a page, in pixels from the upper left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Spot {
    pub x: i32,
    pub y: i32,
}

/// A texture of another process on the graphics card, by the handle that this process has.
#[derive(Debug, Clone, Copy)]
pub struct CardTexture {
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "no other system shows them yet")
    )]
    pub(crate) handle: *mut c_void,
}

impl CardTexture {
    /// The texture with this handle.
    ///
    /// # Safety
    ///
    /// The handle is one of this process for a texture that is shared, and stays open for as
    /// long as this is used.
    #[expect(unsafe_code, reason = "only the caller knows what the handle is")]
    #[must_use]
    pub const unsafe fn new(handle: *mut c_void) -> Self {
        Self { handle }
    }
}

/// What an engine painted.
#[derive(Debug, Clone, Copy)]
pub enum Painted<'a> {
    /// Blue, green, red and one more for each pixel, without gaps between the lines.
    Memory(&'a [u8]),
    /// On the graphics card.
    Card(CardTexture),
}

/// Something that was painted in memory.
#[derive(Default)]
struct Pixels {
    size: Size,
    bytes: Vec<u8>,
}

/// Shows a page in another process. What it shows is gone when this is dropped.
pub struct Sheet {
    way: Way,
    place: Option<(Size, Kept)>,
    /// What was painted on the card.
    card: Option<(Size, system::CardSheet)>,
    popup: Option<Spot>,
    /// What was painted in memory. The page is only kept while something is above it.
    page: Pixels,
    above: Pixels,
}

impl Sheet {
    /// Something that shows nothing yet.
    #[must_use]
    pub fn new(way: Way) -> Self {
        Self {
            way,
            place: None,
            card: None,
            popup: None,
            page: Pixels::default(),
            above: Pixels::default(),
        }
    }

    /// Shows pages in another way from the next picture on.
    pub fn set_way(&mut self, way: Way) {
        if self.way != way {
            self.way = way;
            self.place = None;
            self.card = None;
        }
    }

    /// Where the list is that is open above the page, or that there is none. The page has to
    /// be painted again afterwards.
    pub fn set_popup(&mut self, popup: Option<Spot>) {
        self.popup = popup;
        if popup.is_none() {
            (self.page, self.above) = (Pixels::default(), Pixels::default());
        }
        if let Some((_, card)) = &mut self.card {
            card.place_popup(popup);
        }
    }

    /// Shows what was painted. Says where, if that is new.
    ///
    /// # Errors
    ///
    /// If it cannot be shown in any way.
    pub fn paint(
        &mut self,
        layer: Layer,
        size: Size,
        painted: Painted<'_>,
    ) -> Result<Option<Place>, Problem> {
        if size.is_empty() {
            return Ok(None);
        }
        match painted {
            Painted::Memory(bytes) => self.paint_memory(layer, size, bytes),
            Painted::Card(texture) => self.paint_card(layer, size, texture),
        }
    }

    fn paint_memory(
        &mut self,
        layer: Layer,
        size: Size,
        bytes: &[u8],
    ) -> Result<Option<Place>, Problem> {
        if bytes.len() != length(size) {
            return Err(Problem::Failed);
        }
        let Some(spot) = self.popup else {
            if layer == Layer::Popup {
                return Ok(None);
            }
            return self.write(size, |to| to.copy_from_slice(bytes));
        };
        let pixels = match layer {
            Layer::Page => &mut self.page,
            Layer::Popup => &mut self.above,
        };
        pixels.size = size;
        pixels.bytes.clear();
        pixels.bytes.extend(bytes);
        let page = std::mem::take(&mut self.page);
        if page.size.is_empty() {
            // It is painted soon.
            return Ok(None);
        }
        let above = std::mem::take(&mut self.above);
        let written = self.write(page.size, |to| {
            to.copy_from_slice(&page.bytes);
            put_above(to, page.size, &above, spot);
        });
        (self.page, self.above) = (page, above);
        written
    }

    fn paint_card(
        &mut self,
        layer: Layer,
        size: Size,
        texture: CardTexture,
    ) -> Result<Option<Place>, Problem> {
        let is_other = self.card.as_ref().is_none_or(|(shown, _)| *shown != size);
        if layer == Layer::Page && is_other {
            let mut card = system::CardSheet::new(size, self.way == Way::Card)?;
            card.place_popup(self.popup);
            self.card = Some((size, card));
        }
        let Some((page, card)) = &mut self.card else {
            return Ok(None);
        };
        let page = *page;
        if let Err(problem) = card.take(layer, texture) {
            // The next picture begins from the start, maybe with another card.
            self.card = None;
            return Err(problem);
        }
        if let Some(name) = card.name() {
            card.publish()?;
            let place = Place {
                name: name.to_owned(),
                size: page,
                way: Way::Card,
            };
            return Ok((layer == Layer::Page && is_other).then_some(place));
        }

        let Some((_, mut card)) = self.card.take() else {
            return Ok(None);
        };
        let mut read = Ok(());
        let written = self.write(page, |to| read = card.read(to));
        read?;
        self.card = Some((page, card));
        written
    }

    /// Writes a picture to memory of this size.
    fn write(
        &mut self,
        size: Size,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<Option<Place>, Problem> {
        if let Some((shown, Kept::Memory(memory))) = &mut self.place
            && *shown == size
        {
            fill(memory.next());
            memory.give();
            return Ok(None);
        }
        let mut memory = Writer::new(size)?;
        fill(memory.next());
        memory.give();
        let name = memory.name().to_owned();
        self.place = Some((size, Kept::Memory(memory)));
        Ok(Some(Place {
            name,
            size,
            way: Way::Memory,
        }))
    }
}

const fn length(size: Size) -> usize {
    size.width as usize * size.height as usize * BYTES
}

/// The part of something from `at` on that is inside of a side: where it begins there, where
/// in itself, and how much of it there is.
pub(crate) fn overlap(at: i32, length: u32, side: u32) -> (u32, u32, u32) {
    let hidden = at.min(0).unsigned_abs().min(length);
    let start = at.max(0).unsigned_abs().min(side);
    (start, hidden, (length - hidden).min(side - start))
}

/// Puts pixels on others, as far as they are inside.
fn put_above(to: &mut [u8], size: Size, above: &Pixels, spot: Spot) {
    let (left, skipped, width) = overlap(spot.x, above.size.width, size.width);
    let (top, hidden, height) = overlap(spot.y, above.size.height, size.height);
    if width == 0 || height == 0 {
        return;
    }
    let bytes = |pixels: u32| pixels as usize * BYTES;
    let from = above.bytes.chunks_exact(bytes(above.size.width));
    let lines = to
        .chunks_exact_mut(bytes(size.width))
        .skip(top as usize)
        .zip(from.skip(hidden as usize))
        .take(height as usize);
    for (to, from) in lines {
        let from = &from[bytes(skipped)..][..bytes(width)];
        to[bytes(left)..][..bytes(width)].copy_from_slice(from);
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{MemoryShown, Shown};

    const SIZE: Size = Size::new(4, 3);

    fn plain(size: Size, value: u8) -> Vec<u8> {
        vec![value; length(size)]
    }

    fn look(place: &Place) -> MemoryShown {
        match Shown::open(place) {
            Ok(Shown::Memory(shown)) => shown,
            _ => panic!("it is not in memory"),
        }
    }

    /// The first byte of each pixel, line by line.
    fn pixels(shown: &mut MemoryShown) -> Vec<Vec<u8>> {
        let bytes = shown.take().unwrap();
        bytes
            .chunks(4 * BYTES)
            .map(|line| line.iter().step_by(BYTES).copied().collect())
            .collect()
    }

    #[test]
    fn a_page_is_seen_and_its_place_told_once() {
        let mut sheet = Sheet::new(Way::Memory);
        let mut paint = |size, value| {
            sheet
                .paint(Layer::Page, size, Painted::Memory(&plain(size, value)))
                .unwrap()
        };
        let place = paint(SIZE, 1).unwrap();
        assert_eq!(paint(SIZE, 2), None);
        assert_eq!(pixels(&mut look(&place))[2], [2, 2, 2, 2]);
        assert_eq!(paint(Size::new(2, 2), 3).unwrap().size, Size::new(2, 2));
        assert_eq!(paint(Size::new(0, 2), 3), None);
    }

    #[test]
    fn a_list_is_above_the_page_until_it_closes() {
        let mut sheet = Sheet::new(Way::Memory);
        let page = plain(SIZE, 1);
        let place = sheet
            .paint(Layer::Page, SIZE, Painted::Memory(&page))
            .unwrap();
        let mut shown = look(&place.unwrap());

        sheet.set_popup(Some(Spot { x: 3, y: 1 }));
        let list = Size::new(2, 1);
        for (layer, size, value) in [(Layer::Popup, list, 9), (Layer::Page, SIZE, 1)] {
            let painted = plain(size, value);
            sheet.paint(layer, size, Painted::Memory(&painted)).unwrap();
        }
        assert_eq!(
            pixels(&mut shown),
            [[1, 1, 1, 1], [1, 1, 1, 9], [1, 1, 1, 1]]
        );

        sheet.set_popup(None);
        sheet
            .paint(Layer::Page, SIZE, Painted::Memory(&page))
            .unwrap();
        assert!(pixels(&mut shown).iter().flatten().all(|it| *it == 1));
    }

    #[test]
    fn a_picture_of_another_length_than_its_size_is_refused() {
        let mut sheet = Sheet::new(Way::Memory);
        let painted = sheet.paint(Layer::Page, SIZE, Painted::Memory(&[0; 4]));
        assert_eq!(painted, Err(Problem::Failed));
    }

    #[rstest]
    #[case::inside(1, 2, 5, (1, 0, 2))]
    #[case::over_the_start(-1, 3, 5, (0, 1, 2))]
    #[case::over_the_end(4, 3, 5, (4, 0, 1))]
    #[case::before(-9, 3, 5, (0, 3, 0))]
    #[case::after(9, 3, 5, (5, 0, 0))]
    #[case::over_both(-1, 9, 5, (0, 1, 5))]
    fn only_what_is_inside_is_copied(
        #[case] at: i32,
        #[case] length: u32,
        #[case] side: u32,
        #[case] expected: (u32, u32, u32),
    ) {
        assert_eq!(overlap(at, length, side), expected);
    }
}
