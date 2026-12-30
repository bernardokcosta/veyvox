//! Brings any picture to a texture of the card, in the size and the colours it has to have.

use std::sync::Arc;

use windows::{Win32::Graphics::Direct3D11::ID3D11Texture2D, core::Result};

use super::{
    card::Card,
    convert::Converter,
    surface::{CardPicture, Colours},
    upload::Uploader,
};
use crate::{Part, Picture, Size};

/// Keeps what it needs for pictures like the last one.
#[derive(Default)]
pub(super) struct Bringer {
    converter: Option<Converter>,
    uploader: Option<Uploader>,
}

/// The picture, if it is on this card.
pub(super) fn on_card(card: &Arc<Card>, picture: &Arc<dyn Picture>) -> Option<Arc<CardPicture>> {
    let picture = Arc::clone(picture).as_any().downcast::<CardPicture>();
    picture.ok().filter(|one| Arc::ptr_eq(&one.card, card))
}

impl Bringer {
    /// Writes the picture to a texture of this size, which it fills.
    pub(super) fn bring(
        &mut self,
        card: &Arc<Card>,
        picture: &Arc<dyn Picture>,
        texture: &ID3D11Texture2D,
        size: Size,
        colours: Colours,
    ) -> Result<()> {
        let (surface, part) = if let Some(picture) = on_card(card, picture) {
            (picture.surface.clone(), picture.part)
        } else {
            let own = picture.size();
            let fitting = self.uploader.take().filter(|one| one.is_for(own));
            let uploader = match fitting {
                Some(uploader) => uploader,
                None => Uploader::new(card, own)?,
            };
            let surface = uploader.upload(card, &**picture)?;
            self.uploader = Some(uploader);
            (surface, Part::all(own))
        };

        let from = surface.size;
        let fitting = self.converter.take().filter(|one| one.is_for(from, size));
        let converter = match fitting {
            Some(converter) => converter,
            None => Converter::new(card, from, size)?,
        };
        let target = converter.target(card, texture, colours)?;
        converter.convert(card, &surface, part, &target)?;
        self.converter = Some(converter);
        Ok(())
    }
}
