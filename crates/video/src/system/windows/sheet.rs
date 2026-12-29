//! Pages that an engine painted on the card.

use std::{slice, sync::Arc};

use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, HANDLE},
        Graphics::{
            Direct3D11::{
                D3D11_BIND_FLAG, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, ID3D11Device1, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{Interface as _, Result},
};

use super::{
    card::{About, Card},
    convert::map_when_done,
    share::{Door, about, cannot_share, cannot_show},
};
use crate::{CardTexture, Layer, Problem, Size, Spot, show::overlap};

const BYTES: usize = 4;

/// Shows pages of one size.
pub(crate) struct CardSheet {
    card: Arc<Card>,
    size: Size,
    /// The page, without what is above it.
    own: ID3D11Texture2D,
    above: Option<(Size, ID3D11Texture2D)>,
    spot: Option<Spot>,
    /// Where another process finds it.
    door: Option<Door>,
    /// What this process reads, if it does.
    readable: Option<ID3D11Texture2D>,
}

fn size_of(texture: &ID3D11Texture2D) -> Result<Size> {
    let mut about = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: the place lives until the call returns.
    unsafe { texture.GetDesc(&raw mut about) };
    if about.Format == DXGI_FORMAT_B8G8R8A8_UNORM {
        Ok(Size::new(about.Width, about.Height))
    } else {
        // It would be copied to nothing without saying so.
        Err(E_INVALIDARG.into())
    }
}

impl CardSheet {
    pub(crate) fn new(size: Size, is_shared: bool) -> std::result::Result<Self, Problem> {
        Self::open(size, is_shared).map_err(|error| cannot_share(&error))
    }

    fn open(size: Size, is_shared: bool) -> Result<Self> {
        let card = Card::get()?;
        Ok(Self {
            size,
            own: card.texture(&about(size))?,
            card,
            above: None,
            spot: None,
            door: is_shared.then(|| Door::open(size)).transpose()?,
            readable: None,
        })
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.door.as_ref().map(Door::name)
    }

    /// Copies what was painted. It belongs to the engine again afterwards.
    pub(crate) fn take(
        &mut self,
        layer: Layer,
        texture: CardTexture,
    ) -> std::result::Result<(), Problem> {
        self.copy(layer, texture)
            .map_err(|error| cannot_show(&error))
    }

    fn copy(&mut self, layer: Layer, texture: CardTexture) -> Result<()> {
        let card = &*self.card;
        // SAFETY: whoever made it said that the handle is one for a texture.
        let theirs: ID3D11Texture2D = unsafe {
            card.device
                .cast::<ID3D11Device1>()?
                .OpenSharedResource1(HANDLE(texture.handle))?
        };
        let size = size_of(&theirs)?;
        let to = match layer {
            Layer::Page if size == self.size => &self.own,
            Layer::Page => return Err(E_INVALIDARG.into()),
            Layer::Popup => {
                if self.above.as_ref().is_none_or(|(shown, _)| *shown != size) {
                    self.above = Some((size, card.texture(&about(size))?));
                }
                match &self.above {
                    Some((_, above)) => above,
                    None => return Ok(()),
                }
            }
        };
        // SAFETY: both textures are of the same size and format.
        unsafe {
            card.context.CopyResource(to, &theirs);
            // The engine paints over it as soon as this returns.
            card.context.Flush();
        }
        Ok(())
    }

    pub(crate) fn place_popup(&mut self, spot: Option<Spot>) {
        self.spot = spot;
        if spot.is_none() {
            self.above = None;
        }
    }

    /// Lets the other process see it.
    pub(crate) fn publish(&self) -> std::result::Result<(), Problem> {
        let Some(door) = &self.door else {
            return Ok(());
        };
        door.publish(|context, shared| self.compose(context, shared))
            .map_err(|error| cannot_show(&error))
    }

    /// Copies the page and what is above it to a texture of the same size.
    fn compose(&self, context: &ID3D11DeviceContext, to: &ID3D11Texture2D) {
        // SAFETY: both textures are of the same size and format.
        unsafe { context.CopyResource(to, &self.own) };
        let (Some(spot), Some((size, above))) = (self.spot, &self.above) else {
            return;
        };
        let (left, skipped, width) = overlap(spot.x, size.width, self.size.width);
        let (top, hidden, height) = overlap(spot.y, size.height, self.size.height);
        if width == 0 || height == 0 {
            return;
        }
        let part = D3D11_BOX {
            left: skipped,
            top: hidden,
            front: 0,
            right: skipped + width,
            bottom: hidden + height,
            back: 1,
        };
        // SAFETY: the part is inside of both, and lives until the call returns.
        unsafe {
            context.CopySubresourceRegion(to, 0, left, top, 0, above, 0, Some(&raw const part));
        }
    }

    /// Brings it to the memory of the computer.
    pub(crate) fn read(&mut self, to: &mut [u8]) -> std::result::Result<(), Problem> {
        self.bring(to).map_err(|error| cannot_show(&error))
    }

    fn bring(&mut self, to: &mut [u8]) -> Result<()> {
        let card = Arc::clone(&self.card);
        let readable = match self.readable.take() {
            Some(readable) => readable,
            None => card.texture(&About {
                usage: D3D11_USAGE_STAGING,
                access: D3D11_CPU_ACCESS_READ,
                ..About::new(
                    self.size,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    D3D11_BIND_FLAG::default(),
                )
            })?,
        };
        self.compose(&card.context, &readable);
        let mapped = map_when_done(&card, &readable)?;
        let (stride, line) = (mapped.RowPitch as usize, self.size.width as usize * BYTES);
        let last = self.size.height as usize - 1;
        // SAFETY: a mapped texture has this many lines with this pitch, of which the last one
        // may end with its pixels, until it is unmapped below.
        let bytes =
            unsafe { slice::from_raw_parts(mapped.pData.cast::<u8>(), stride * last + line) };
        for (to, from) in to.chunks_mut(line).zip(bytes.chunks(stride)) {
            to.copy_from_slice(&from[..line]);
        }
        // SAFETY: it is mapped, and `bytes` is not used any more.
        unsafe { card.context.Unmap(&readable, 0) };
        self.readable = Some(readable);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::{
        Direct3D11::{D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE},
        Dxgi::{DXGI_SHARED_RESOURCE_READ, IDXGIResource1},
    };

    use super::*;

    /// What an engine painted, all in one colour.
    fn painted(size: Size, value: u8) -> Result<(ID3D11Texture2D, HANDLE)> {
        let card = Card::get()?;
        let texture = card.texture(&About {
            misc: D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE,
            ..about(size)
        })?;
        let bytes = vec![value; size.width as usize * size.height as usize * BYTES];
        // SAFETY: there are as many bytes as the texture has, and the calls end with them.
        unsafe {
            let stride = size.width * 4;
            card.context
                .UpdateSubresource(&texture, 0, None, bytes.as_ptr().cast(), stride, 0);
            card.context.Flush();
            let access = DXGI_SHARED_RESOURCE_READ.0;
            let handle = texture
                .cast::<IDXGIResource1>()?
                .CreateSharedHandle(None, access, None)?;
            Ok((texture, handle))
        }
    }

    #[test]
    fn a_page_on_the_card_is_copied_with_what_is_above_it() {
        // Without a card there is nothing to test.
        let size = Size::new(8, 4);
        let Ok((_page, handle)) = painted(size, 10) else {
            return;
        };
        let (_list, above) = painted(Size::new(4, 2), 90).unwrap();
        let mut sheet = CardSheet::new(size, true).unwrap();
        assert!(sheet.name().is_some());

        sheet.place_popup(Some(Spot { x: 6, y: -1 }));
        for (layer, handle) in [(Layer::Page, handle), (Layer::Popup, above)] {
            let texture = CardTexture { handle: handle.0 };
            sheet.take(layer, texture).unwrap();
        }
        sheet.publish().unwrap();

        let mut bytes = vec![0; 8 * 4 * BYTES];
        sheet.read(&mut bytes).unwrap();
        let first = |line: usize| -> Vec<u8> {
            let line = &bytes[line * 8 * BYTES..][..8 * BYTES];
            line.iter().step_by(BYTES).copied().collect()
        };
        assert_eq!(first(0), [10, 10, 10, 10, 10, 10, 90, 90]);
        assert_eq!(first(1), [10; 8]);
    }

    #[test]
    fn what_is_no_texture_is_refused() {
        let Ok(mut sheet) = CardSheet::new(Size::new(8, 4), false) else {
            return;
        };
        let nothing = CardTexture {
            handle: std::ptr::null_mut(),
        };
        assert_eq!(sheet.take(Layer::Page, nothing), Err(Problem::Failed));
    }
}
