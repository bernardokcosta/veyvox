//! Android: cameras and the screen draw on something that Rust reads, codecs are those of the
//! phone.
//!
//! Which camera there is, whether the person allows it and what the screen shows is asked in
//! Java; the pictures never pass through it.

mod camera;
mod codecs;
mod decoder;
mod encoder;
mod film;
mod reader;
mod screen;

pub(crate) use camera::{cameras, capture_camera};
pub(crate) use codecs::codecs;
pub use film::FilmFile;
pub(crate) use screen::capture_screen;

use crate::{Picker, Problem, Source};

/// The system asks by itself, each time.
pub(crate) const fn picks_source() -> Picker {
    Picker::System
}

/// Nobody but the system knows what there is.
#[expect(clippy::unnecessary_wraps, reason = "other systems can fail to tell")]
pub(crate) const fn sources() -> Result<Vec<Source>, Problem> {
    Ok(Vec::new())
}

fn problem(refusal: veyvox_java::Refusal) -> Problem {
    use veyvox_java::Refusal;

    match refusal {
        Refusal::Denied => Problem::Denied,
        Refusal::Cancelled => Problem::Cancelled,
        Refusal::Missing => Problem::Missing,
        Refusal::Busy => Problem::Busy,
        Refusal::Failed => Problem::Failed,
    }
}
