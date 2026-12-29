//! Windows: Direct3D 11 for pictures, Media Foundation for codecs.
//!
//! Everything uses the same device of the same graphics card, so that a picture goes from the
//! capture to the encoder, and from the decoder to the window, without being copied to the
//! memory of the computer. All of it is COM, which counts its users: a value of these types is
//! alive for as long as somebody has it, and the card is told that several threads use it.

mod bring;
#[expect(unsafe_code, reason = "Direct3D")]
mod card;
#[expect(unsafe_code, reason = "calls to Windows")]
mod colour;
#[expect(unsafe_code, reason = "Direct3D")]
mod convert;
#[expect(unsafe_code, reason = "Media Foundation")]
mod decoder;
#[expect(unsafe_code, reason = "Media Foundation")]
mod encoder;
#[expect(
    unsafe_code,
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "Media Foundation, and what `implement` writes"
)]
mod events;
#[expect(unsafe_code, reason = "Media Foundation")]
mod media;
#[expect(unsafe_code, reason = "Direct3D")]
mod peak;
#[expect(unsafe_code, reason = "a call to Windows")]
mod scale;
#[expect(unsafe_code, reason = "Direct3D and handles of windows")]
mod screen;
#[expect(unsafe_code, reason = "Direct3D")]
mod share;
#[expect(unsafe_code, reason = "Direct3D")]
mod sheet;
#[expect(unsafe_code, reason = "calls to Windows")]
mod sources;
mod surface;
#[expect(unsafe_code, reason = "Direct2D")]
mod tone;
#[expect(unsafe_code, reason = "Direct3D")]
mod upload;
#[expect(unsafe_code, reason = "Direct3D and OpenGL")]
mod view;

mod available;
#[expect(
    unsafe_code,
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "Media Foundation, and what `implement` writes"
)]
mod camera;

pub(crate) use available::codecs;
pub(crate) use camera::{cameras, capture_camera};
pub(crate) use scale::see_every_pixel;
pub(crate) use screen::capture_screen;
pub(crate) use share::CardShow;
pub(crate) use sheet::CardSheet;
pub(crate) use sources::sources;
pub(crate) use view::CardView;
