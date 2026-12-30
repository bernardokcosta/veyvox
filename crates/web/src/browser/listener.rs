//! Hearing what happens in a page.

use std::fmt;

use wasm_bindgen::{JsCast as _, JsValue, closure::Closure, convert::FromWasmAbi};
use web_sys::EventTarget;

/// Calls something whenever an event happens, for as long as this exists.
pub(crate) struct Listener<E: FromWasmAbi + 'static> {
    target: EventTarget,
    event: &'static str,
    callback: Closure<dyn FnMut(E)>,
}

impl<E: FromWasmAbi + 'static> Listener<E> {
    pub(crate) fn new(
        target: &EventTarget,
        event: &'static str,
        callback: impl FnMut(E) + 'static,
    ) -> Result<Self, JsValue> {
        let callback = Closure::<dyn FnMut(E)>::new(callback);
        target.add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())?;
        Ok(Self {
            target: target.clone(),
            event,
            callback,
        })
    }

    /// Goes on until the page is closed.
    pub(crate) fn forever(self) {
        std::mem::forget(self);
    }
}

impl<E: FromWasmAbi + 'static> Drop for Listener<E> {
    fn drop(&mut self) {
        let callback = self.callback.as_ref().unchecked_ref();
        let _ = self
            .target
            .remove_event_listener_with_callback(self.event, callback);
    }
}

impl<E: FromWasmAbi + 'static> fmt::Debug for Listener<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Listener({})", self.event)
    }
}
