//! How much room lists leave below for the own area, which floats over them.

use dioxus::prelude::*;

/// Between the last row and the own area.
const GAP: f64 = 24.0;
/// The own area without a call.
const LOWEST: f64 = 52.0;

/// How high the own area is.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Under(Signal<f64>);

impl Under {
    pub(super) fn set(mut self, height: f64) {
        #[expect(
            clippy::float_cmp,
            reason = "the same size is measured as the same number"
        )]
        if *self.0.peek() != height {
            self.0.set(height);
        }
    }
}

pub(super) fn use_under_provider() -> Under {
    use_context_provider(|| Under(Signal::new(LOWEST)))
}

/// The room below a list, in pixels.
pub(super) fn use_under() -> f64 {
    let Under(height) = use_context();
    height() + GAP
}
