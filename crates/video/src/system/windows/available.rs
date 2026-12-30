//! Which codecs the graphics card has.

use std::sync::Arc;

use super::{
    card::Card,
    decoder::{self, CardDecoder},
    encoder::CardEncoder,
    media,
};
use crate::{Codecs, Decoder, Encoder, Profile};

/// The codecs of this computer.
pub(crate) fn codecs() -> Arc<dyn Codecs> {
    let codecs = Card::get().and_then(|card| {
        let found = media::encoders(&card)?;
        Ok(CardCodecs {
            encoder: found
                .first()
                .map(|one| media::name(one).unwrap_or_else(|| "Media Foundation".into())),
            decodes: decoder::is_there(&card),
        })
    });
    let codecs = codecs.unwrap_or_else(|error| {
        tracing::info!(%error, "there is no graphics card for video");
        CardCodecs::default()
    });
    tracing::info!(?codecs, "codecs of the graphics card");
    Arc::new(codecs)
}

#[derive(Debug, Default)]
struct CardCodecs {
    /// What encodes, if anything does.
    encoder: Option<String>,
    decodes: bool,
}

/// All that the codecs of cards know, the best first.
fn profiles(are_there: bool) -> Vec<Profile> {
    if are_there {
        vec![Profile::High, Profile::ConstrainedBaseline]
    } else {
        Vec::new()
    }
}

impl Codecs for CardCodecs {
    fn encodes(&self) -> Vec<Profile> {
        profiles(self.encoder.is_some())
    }

    fn decodes(&self) -> Vec<Profile> {
        profiles(self.decodes)
    }

    fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>> {
        let name = self.encoder.clone()?;
        Some(Box::new(CardEncoder::new(name, profile)))
    }

    fn decoder(&self) -> Option<Box<dyn Decoder>> {
        self.decodes
            .then(|| Box::<CardDecoder>::default() as Box<dyn Decoder>)
    }
}
