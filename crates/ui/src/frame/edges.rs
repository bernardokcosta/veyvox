//! Where the parts of the frame are that nothing may float over.

use dioxus::prelude::*;

/// How wide the spaces at the left are.
const RAIL: f64 = 72.0;
/// How far the own area is from the edges of the window.
pub(super) const INSET: f64 = 10.0;

/// In pixels of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Edges {
    /// Where the spaces at the left end.
    pub(crate) rail: f64,
    /// Where the own area ends at the right, and how high it reaches from below.
    pub(crate) own: (f64, f64),
    /// How high the field for messages reaches from below, 0 where there is none.
    pub(crate) floor: f64,
}

pub(crate) fn use_edges_provider() {
    use_context_provider(|| {
        Signal::new(Edges {
            rail: RAIL,
            own: (0.0, 0.0),
            floor: 0.0,
        })
    });
    use_context_provider(|| Drawer(Signal::new(false)));
}

/// Whether the right column is out, where it only lies over the conversation.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Drawer(pub(super) Signal<bool>);

pub(crate) fn use_edges_of_frame() -> Signal<Edges> {
    use_context()
}
