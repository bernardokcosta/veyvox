//! Pictures on the graphics card.

use std::{any::Any, sync::Arc};

use parking_lot::Mutex;
use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_VIDEO_ENCODER,
        ID3D11Texture2D,
    },
    Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12,
    core::Result,
};

use super::card::{About, Card};
use crate::{Part, Picture, PlanesMut, Size, Unreadable};

/// How the numbers of a picture become colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Colours {
    /// Red, green and blue from 0 to 255, as on a screen.
    Screen,
    /// Brightness and colour as in television of the past.
    Bt601,
    /// The same as in high definition.
    Bt709,
}

/// A place on the card. Decoders have many pictures in one texture.
#[derive(Debug, Clone)]
pub(super) struct Surface {
    pub(super) texture: ID3D11Texture2D,
    pub(super) slice: u32,
    pub(super) colours: Colours,
    /// How large the texture is, which can be more than the picture.
    pub(super) size: Size,
}

/// A picture on the card.
pub(super) struct CardPicture {
    pub(super) card: Arc<Card>,
    pub(super) surface: Surface,
    /// Which part of the surface it is.
    pub(super) part: Part,
    /// How large it wants to be.
    size: Size,
    /// Nobody else writes to the surface for as long as this is kept.
    keep: Arc<dyn Any + Send + Sync>,
}

impl CardPicture {
    pub(super) fn new(
        card: Arc<Card>,
        surface: Surface,
        part: Part,
        keep: Arc<dyn Any + Send + Sync>,
    ) -> Self {
        Self {
            card,
            surface,
            size: part.size,
            part,
            keep,
        }
    }

    /// Whether an encoder of this size can take the surface as it is.
    pub(super) fn is_whole(&self, size: Size) -> bool {
        self.surface.colours != Colours::Screen
            && self.surface.size == size
            && self.surface.slice == 0
            && self.part == Part::all(size)
    }
}

impl Picture for CardPicture {
    fn size(&self) -> Size {
        self.size
    }

    fn write_to(&self, planes: PlanesMut<'_>) -> std::result::Result<(), Unreadable> {
        self.card.read(self, planes).map_err(|error| {
            tracing::debug!(%error, "a picture cannot be read from the graphics card");
            Unreadable
        })
    }

    fn part(self: Arc<Self>, part: Part, size: Size) -> Arc<dyn Picture> {
        if part == Part::all(self.size) && size == self.size {
            return self;
        }
        Arc::new(Self {
            card: Arc::clone(&self.card),
            surface: self.surface.clone(),
            part: self.part.within(self.size, part),
            size,
            keep: Arc::clone(&self.keep),
        })
    }

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

/// Textures of one size that are used again and again.
pub(super) struct Pool {
    card: Arc<Card>,
    size: Size,
    most: usize,
    shared: Arc<Mutex<Shelf>>,
}

#[derive(Default)]
struct Shelf {
    free: Vec<ID3D11Texture2D>,
    made: usize,
}

/// A texture of a pool. It goes back when it is dropped.
pub(super) struct Taken {
    texture: ID3D11Texture2D,
    home: Arc<Mutex<Shelf>>,
}

impl Pool {
    /// A pool that never has more than so many.
    pub(super) fn new(card: Arc<Card>, size: Size, most: usize) -> Self {
        Self {
            card,
            size,
            most,
            shared: Arc::default(),
        }
    }

    pub(super) fn size(&self) -> Size {
        self.size
    }

    /// A free one. `None` while all are in use, so that whoever makes pictures leaves one out
    /// when nobody takes them.
    pub(super) fn take(&self) -> Result<Option<Taken>> {
        let mut state = self.shared.lock();
        let texture = match state.free.pop() {
            Some(texture) => texture,
            None if state.made == self.most => return Ok(None),
            None => {
                let bind = D3D11_BIND_RENDER_TARGET
                    | D3D11_BIND_SHADER_RESOURCE
                    | D3D11_BIND_VIDEO_ENCODER;
                let about = About::new(self.size, DXGI_FORMAT_NV12, bind);
                let texture = self.card.texture(&about)?;
                state.made += 1;
                texture
            }
        };
        drop(state);
        Ok(Some(Taken {
            texture,
            home: Arc::clone(&self.shared),
        }))
    }
}

impl Taken {
    pub(super) fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    /// The picture that was written to it.
    pub(super) fn into_picture(self, card: Arc<Card>, size: Size) -> CardPicture {
        let surface = Surface {
            texture: self.texture.clone(),
            slice: 0,
            colours: Colours::Bt709,
            size,
        };
        CardPicture::new(card, surface, Part::all(size), Arc::new(self))
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.home.lock().free.push(self.texture.clone());
    }
}
