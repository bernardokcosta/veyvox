//! Linux: X11 or the portal of the desktop with `PipeWire` for screens, V4L2 for
//! cameras, VA-API for codecs.
//!
//! Pictures are in the memory of the computer. X11 and D-Bus are spoken without their
//! libraries, and those of `PipeWire` and VA-API are only loaded when they are needed: the
//! same program starts everywhere.

mod camera;
mod library;
#[expect(unsafe_code, reason = "memory that is shared with others")]
mod memory;
mod pipewire;
mod portal;
mod session;
mod va;
mod x11;

use std::sync::Arc;

use crate::{Picker, Problem, ScreenSetup, Source, screen::See, worker::Work};

pub(crate) use camera::{cameras, capture_camera};
pub(crate) use session::picks_source;
pub(crate) use va::codecs;

/// Everything that can be captured, with what is on it. Nothing where the system asks itself.
pub(crate) fn sources() -> Result<Vec<Source>, Problem> {
    match picks_source() {
        Picker::App => x11::sources(),
        Picker::System => Ok(Vec::new()),
    }
}

/// Captures until it is told to stop or what it captures is gone.
pub(crate) fn capture_screen(
    setup: &ScreenSetup,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    match &setup.source {
        Some(source) => x11::capture(source, setup.plan, work, opened, see),
        None => pipewire::capture(setup.plan, work, opened, see),
    }
}
