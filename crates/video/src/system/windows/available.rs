//! Which codecs the graphics card has.

use std::sync::Arc;

use super::{
    card::Card,
    decoder::{self, CardDecoder},
    encoder::CardEncoder,
    media,
};
use crate::{Codecs, Decoder, Encoder, Profile};

/// All that the codecs of cards know, the best first.
const PROFILES: [Profile; 3] = [Profile::Hevc, Profile::High, Profile::ConstrainedBaseline];

/// The codecs of this computer.
pub(crate) fn codecs() -> Arc<dyn Codecs> {
    let codecs = Card::get().map(|card| CardCodecs {
        encodes: PROFILES
            .into_iter()
            .filter_map(|profile| {
                let found = media::encoders(&card, profile).ok()?;
                let name = media::name(found.first()?);
                Some((profile, name.unwrap_or_else(|| "Media Foundation".into())))
            })
            .collect(),
        decodes: PROFILES
            .into_iter()
            .filter(|profile| decoder::is_there(&card, *profile))
            .collect(),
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
    /// With the name of what does it.
    encodes: Vec<(Profile, String)>,
    decodes: Vec<Profile>,
}

impl Codecs for CardCodecs {
    fn encodes(&self) -> Vec<Profile> {
        self.encodes.iter().map(|(profile, _)| *profile).collect()
    }

    fn decodes(&self) -> Vec<Profile> {
        self.decodes.clone()
    }

    fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>> {
        let (_, name) = self.encodes.iter().find(|(one, _)| *one == profile)?;
        Some(Box::new(CardEncoder::new(name.clone(), profile)))
    }

    fn decoder(&self, profile: Profile) -> Option<Box<dyn Decoder>> {
        let is_there = self.decodes.contains(&profile);
        is_there.then(|| Box::new(CardDecoder::new(profile)) as Box<dyn Decoder>)
    }
}
