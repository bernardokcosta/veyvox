//! What carries a call: it opens devices, sends, receives and plays.

use std::{rc::Rc, time::Duration};

use dioxus::prelude::*;
use veyvox_call::engine::{EngineNews, EngineOrder, View};

use crate::host::Wait;

/// What happens to the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineCall {
    /// It says something.
    Said(EngineNews),
    /// It ended by itself. The next one knows nothing of what this one was told.
    Ended,
}

/// How a picture is put into a place of another shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// All of it, with something empty beside it.
    Whole,
    /// Nothing empty, and something of it cut off.
    Filled,
}

/// What carries calls: another program on a computer, WebRTC in a browser. It decides
/// nothing.
pub trait Engine {
    /// The time since some moment, by a clock that goes on while the computer sleeps.
    fn uptime(&self) -> Duration;

    /// Tells it something, and starts it if it does not run. Comes back at once.
    fn order(&self, order: EngineOrder);

    /// What happens next. Asked again after every answer, by one caller.
    fn next(&self) -> Wait<EngineCall>;

    /// The pictures of a camera or a shared screen, as large as what they are in. Nothing
    /// is there until the first one arrives.
    ///
    /// # Errors
    ///
    /// As for any component.
    fn pictures(&self, view: View, fit: Fit, is_mirrored: bool) -> Element;
}

pub(crate) fn use_engine() -> Rc<dyn Engine> {
    use_context::<Rc<dyn Engine>>()
}
