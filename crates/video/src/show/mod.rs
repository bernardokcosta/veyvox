//! Pictures that one process has and another shows.
//!
//! On Windows they stay on the graphics card. Everywhere else, and wherever that does not
//! work, they go through memory that both processes have. Neither process waits for the
//! other, and one that ends takes nothing with it.

mod memory;
#[expect(unsafe_code, reason = "memory of two processes")]
mod pages;
mod sheet;

use std::sync::Arc;

use memory::{Reader, Writer};
#[cfg(windows)]
pub(crate) use pages::new_name;
#[cfg(windows)]
pub(crate) use sheet::overlap;
pub use sheet::{CardTexture, Layer, Painted, Sheet, Spot};

use crate::{Picture, Problem, Size, system};

/// How pictures come to the other process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Way {
    /// On the graphics card, if both processes use the same one.
    #[default]
    Card,
    /// Through memory.
    Memory,
}

/// Where the other process finds pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Nobody else has something of this name.
    pub name: String,
    /// How large the pictures are.
    pub size: Size,
    /// How they get there.
    pub way: Way,
}

impl Place {
    /// Takes away what is left of it when the process that made it failed.
    pub fn forget(&self) {
        if self.way == Way::Memory {
            pages::forget(&self.name);
        }
    }
}

/// Shows pictures in another process. What it shows is gone when this is dropped, or as soon
/// as the other process does not look any more.
pub struct Show {
    way: Way,
    place: Option<(Size, Kept)>,
}

enum Kept {
    Card(system::CardShow),
    Memory(Writer),
}

impl Show {
    /// Something that shows nothing yet. Where there is no card, memory it is.
    #[must_use]
    pub fn new(way: Way) -> Self {
        Self { way, place: None }
    }

    /// Shows a picture, whose longer side becomes no longer than this many pixels. Says where,
    /// if that is new.
    ///
    /// # Errors
    ///
    /// If it cannot be shown in any way.
    pub fn show(
        &mut self,
        picture: &Arc<dyn Picture>,
        longest: u32,
    ) -> Result<Option<Place>, Problem> {
        let size = picture.size();
        let longest = longest.max(2);
        let size = size.fit_into(Size::new(longest, longest)).even();

        if let Some((shown, kept)) = &mut self.place
            && *shown == size
        {
            let done = match kept {
                Kept::Card(card) => card.show(picture),
                Kept::Memory(memory) => memory.show(picture),
            };
            if done.is_ok() {
                return Ok(None);
            }
        }

        // Another size, or the card is gone. Both need a new place.
        self.place = None;
        if self.way == Way::Card {
            match system::CardShow::new(size).and_then(|mut card| {
                card.show(picture)?;
                Ok(card)
            }) {
                Ok(card) => {
                    let name = card.name().to_owned();
                    self.place = Some((size, Kept::Card(card)));
                    return Ok(Some(Place {
                        name,
                        size,
                        way: Way::Card,
                    }));
                }
                Err(_) => self.way = Way::Memory,
            }
        }
        let mut memory = Writer::new(size)?;
        memory.show(picture)?;
        let name = memory.name().to_owned();
        self.place = Some((size, Kept::Memory(memory)));
        Ok(Some(Place {
            name,
            size,
            way: Way::Memory,
        }))
    }
}

/// Pictures of another process.
pub enum Shown {
    /// On the graphics card.
    Card(CardShown),
    /// In memory.
    Memory(MemoryShown),
}

/// Pictures of another process that are on the graphics card, for OpenGL.
pub struct CardShown(system::CardView);

/// Pictures of another process that are in memory.
pub struct MemoryShown(Reader);

impl Shown {
    /// Looks at pictures of another process. For those on the card, the context of OpenGL that
    /// draws them has to be the one of this thread.
    ///
    /// # Errors
    ///
    /// If they are not there any more, or this process cannot have them in this way.
    pub fn open(place: &Place) -> Result<Self, Problem> {
        Ok(match place.way {
            Way::Card => Self::Card(CardShown(system::CardView::open(place)?)),
            Way::Memory => Self::Memory(MemoryShown(Reader::open(&place.name, place.size)?)),
        })
    }
}

impl CardShown {
    /// Takes the newest picture, `None` before there is one. The texture of OpenGL it is in
    /// stays the same, and keeps the picture until this is called again. The context has to be the one it was opened with.
    ///
    /// # Errors
    ///
    /// If the other process does not show anything there any more.
    pub fn take(&mut self) -> Result<Option<u32>, Problem> {
        self.0.take()
    }
}

impl MemoryShown {
    /// The newest picture: blue, green, red and nothing for each pixel, without gaps between
    /// the lines. `None` before there is one.
    #[must_use]
    pub fn take(&mut self) -> Option<&[u8]> {
        self.0.take()
    }
}
