//! Programs that a browser runs for a page also while nobody has it open.

use std::rc::Rc;

use tokio::sync::Notify;
use wasm_bindgen::JsValue;
use web_sys::{
    Event, RegistrationOptions, ServiceWorker, ServiceWorkerContainer, ServiceWorkerRegistration,
    ServiceWorkerState, Window, js_sys::Reflect,
};

use super::{Listener, done};

/// What keeps them. A browser has none for a page that does not come over https.
pub(super) fn container(window: &Window) -> Option<ServiceWorkerContainer> {
    let container = Reflect::get(&window.navigator(), &"serviceWorker".into()).ok()?;
    container.is_object().then(|| container.into())
}

/// Installs a program for the pages below `scope`, or finds the one that is there.
pub(super) async fn register(
    container: &ServiceWorkerContainer,
    script: &str,
    scope: &str,
) -> Result<ServiceWorkerRegistration, JsValue> {
    let options = RegistrationOptions::new();
    options.set_scope(scope);
    let done = done(container.register_with_options(script, &options)).await?;
    Ok(done.into())
}

/// Waits until a program that is being installed got to another state than this.
pub(super) async fn left(
    worker: &ServiceWorker,
    state: ServiceWorkerState,
) -> Result<ServiceWorkerState, JsValue> {
    let changed = Rc::new(Notify::new());
    let told = Rc::clone(&changed);
    let _listener = Listener::new(worker, "statechange", move |_: Event| told.notify_one())?;
    while worker.state() == state {
        changed.notified().await;
    }
    Ok(worker.state())
}
