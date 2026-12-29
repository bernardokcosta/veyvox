//! Where something is, in the pixels that the interface is written in.
//!
//! A browser counts sizes in those, but the places of elements and of the mouse in the
//! pixels of its window: with everything 150 % as large, half as many again. The engine of
//! the app has only one way to count.

use std::cell::Cell;

use dioxus::{
    html::TouchPoint,
    html::geometry::{ClientPoint, PixelsRect},
    prelude::*,
};

thread_local! {
    /// How many pixels of the window one of the interface has. It is the same everywhere in
    /// a window, and this is only asked where there is one.
    static RATIO: Cell<f64> = const { Cell::new(1.0) };
}

pub(crate) fn set_ratio(ratio: f64) {
    RATIO.set(ratio);
}

/// Where the mouse was.
pub(crate) fn point<Data: InteractionLocation>(event: &Event<Data>) -> ClientPoint {
    event.client_coordinates() / RATIO.get()
}

/// Where a finger is.
pub(crate) fn finger(finger: &TouchPoint) -> ClientPoint {
    finger.client_coordinates() / RATIO.get()
}

/// So many pixels of the window, in those of the interface.
pub(crate) fn length(length: f64) -> f64 {
    length / RATIO.get()
}

/// Where an element is in the window.
pub(crate) async fn around(element: &MountedData) -> MountedResult<PixelsRect> {
    let ratio = RATIO.get();
    element.get_client_rect().await.map(|around| around / ratio)
}
