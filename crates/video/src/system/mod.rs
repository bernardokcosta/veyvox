//! What each system has for cameras, screens and codecs.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
pub use android::FilmFile;
#[cfg(target_os = "android")]
pub(crate) use android::{
    cameras, capture_camera, capture_screen, codecs, picks_source, sources,
};
#[cfg(target_os = "linux")]
pub(crate) use linux::{cameras, capture_camera, capture_screen, codecs, picks_source, sources};
#[cfg(target_os = "macos")]
pub use macos::BufferPicture;
#[cfg(target_os = "macos")]
pub(crate) use macos::{cameras, capture_camera, capture_screen, codecs, sources};
#[cfg(windows)]
pub(crate) use windows::{cameras, capture_camera, capture_screen, codecs, sources};

#[cfg(windows)]
pub(crate) use windows::{CardSheet, CardShow, CardView, see_every_pixel};

#[cfg(not(windows))]
mod no_card;
#[cfg(not(windows))]
pub(crate) use no_card::{CardSheet, CardShow, CardView};

/// Windows and macOS say what there is.
#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub(crate) fn picks_source() -> crate::Picker {
    crate::Picker::App
}
