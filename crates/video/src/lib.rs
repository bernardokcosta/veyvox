//! Cameras, screens and video codecs of a computer.
//!
//! Pictures stay where they are made, on the graphics card if it can be, from the capture
//! through the encoder and from the decoder to the window. [`Picture`] is what they have in
//! common. Nothing here knows WebRTC: `veyvox-rtc` brings the two together.

// macOS has no use for these: WebRTC has its own encoders for it.
#[cfg(not(target_os = "macos"))]
mod annex_b;
mod camera;
mod capture;
mod codec;
mod film;
#[cfg(not(target_os = "macos"))]
mod inbox;
#[cfg(not(windows))]
mod live;
mod matrix;
#[cfg(not(any(windows, target_os = "android")))]
mod nv12;
mod picture;
#[cfg(any(target_os = "android", target_os = "linux"))]
#[cfg_attr(
    target_os = "android",
    expect(dead_code, reason = "the system shows by itself what can be captured")
)]
mod pixels;
#[cfg(any(target_os = "android", test))]
mod planes;
mod screen;
mod show;
#[cfg(not(target_os = "macos"))]
mod steady;
mod system;
#[cfg(any(target_os = "android", test))]
mod upright;
mod worker;

use std::sync::Arc;

pub use camera::{Camera, CameraDevice, cameras};
pub use capture::{Plan, Problem};
pub use codec::*;
pub use film::{FileSource, FilmFacts, FilmPart, FilmPicture, Unplayable};
pub use matrix::{Written, to_usual_colours};
pub use picture::*;
pub use screen::*;
pub use show::{
    CardShown, CardTexture, Layer, MemoryShown, Painted, Place, Sheet, Show, Shown, Spot, Way,
};
#[cfg(target_os = "macos")]
pub use system::BufferPicture;
#[cfg(target_os = "android")]
pub use system::FilmFile;

/// Lets this program see screens and windows as large as they are, whatever scale they are
/// shown in. To be called before anything else, by a program that has no window itself.
pub fn see_every_pixel() {
    #[cfg(windows)]
    system::see_every_pixel();
}

/// The codecs of the graphics card. Looks for them each time it is called.
#[must_use]
pub fn codecs() -> Arc<dyn Codecs> {
    system::codecs()
}
