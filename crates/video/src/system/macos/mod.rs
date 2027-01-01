//! Screens through `ScreenCaptureKit` and cameras through `AVFoundation`, from macOS 12.3 on.

mod camera;
mod content;
#[expect(unsafe_code, reason = "drawing into memory")]
mod image;
mod newest;
mod permission;
#[expect(unsafe_code, reason = "the memory of the system's pictures")]
mod picture;
#[expect(unsafe_code, reason = "questions to the window server")]
mod place;
mod problem;
mod screen;
mod sources;
mod thumbnail;

use std::sync::Arc;

pub(crate) use camera::{cameras, capture_camera};
pub use picture::BufferPicture;
pub(crate) use screen::capture_screen;
pub(crate) use sources::sources;

use crate::{Codecs, Decoder, Encoder, Profile};

/// WebRTC brings its own codecs for `VideoToolbox`, which take a [`BufferPicture`] as it is.
struct OfWebRtc;

impl Codecs for OfWebRtc {
    fn encodes(&self) -> Vec<Profile> {
        Vec::new()
    }

    fn decodes(&self) -> Vec<Profile> {
        Vec::new()
    }

    fn encoder(&self, _: Profile) -> Option<Box<dyn Encoder>> {
        None
    }

    fn decoder(&self, _: Profile) -> Option<Box<dyn Decoder>> {
        None
    }
}

pub(crate) fn codecs() -> Arc<dyn Codecs> {
    Arc::new(OfWebRtc)
}
