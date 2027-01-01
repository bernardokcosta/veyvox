//! H.264 with the graphics card, through VA-API.
//!
//! Only encoding: WebRTC decodes in software, which every computer that shows a call can.

mod abi;
mod bits;
#[expect(unsafe_code, reason = "calls to a library of the system")]
mod display;
mod encoder;
mod headers;
#[expect(unsafe_code, reason = "the functions of a library of the system")]
mod library;
mod session;
mod upload;

use std::sync::Arc;

use crate::{Codecs, Decoder, Encoder, Profile};
use display::Display;
use encoder::CardEncoder;

/// The codecs of this computer.
pub(crate) fn codecs() -> Arc<dyn Codecs> {
    let codecs = Display::find(Profile::High)
        .or_else(|_| Display::find(Profile::ConstrainedBaseline))
        .map(|(display, _)| CardCodecs {
            name: display.name(),
            // The best first.
            encodes: [Profile::High, Profile::ConstrainedBaseline]
                .into_iter()
                .filter(|&profile| display.way(profile).is_some())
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
    name: String,
    encodes: Vec<Profile>,
}

impl Codecs for CardCodecs {
    fn encodes(&self) -> Vec<Profile> {
        self.encodes.clone()
    }

    fn decodes(&self) -> Vec<Profile> {
        Vec::new()
    }

    fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>> {
        self.encodes
            .contains(&profile)
            .then(|| Box::new(CardEncoder::new(self.name.clone(), profile)) as Box<dyn Encoder>)
    }

    fn decoder(&self, _: Profile) -> Option<Box<dyn Decoder>> {
        None
    }
}
