//! Screens and windows of X11, which shows them to every program.

mod capture;
mod cursor;
mod display;
mod grab;
mod icon;
mod sources;

use x11rb::errors::{ConnectError, ReplyOrIdError};

use crate::Problem;

pub(super) use capture::capture;
pub(super) use sources::sources;

type Result<T> = std::result::Result<T, ReplyOrIdError>;

fn failed(error: &ReplyOrIdError) -> Problem {
    tracing::warn!(%error, "the X server failed");
    Problem::Failed
}

fn unreachable(error: &ConnectError) -> Problem {
    tracing::warn!(%error, "there is no X server");
    Problem::Missing
}
