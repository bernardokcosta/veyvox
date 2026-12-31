//! New versions of the page.
//!
//! Whoever opens the page gets the newest one. This is for a page that stays open: `sw.js` keeps
//! the page, and a new one waits until this says that it may take over: the page
//! has to be loaded again then, which ends a call. So that happens only while nobody is in one,
//! neither here nor in another tab. Which tabs are is known by a lock that each of them holds.

use std::{cell::RefCell, rc::Rc, time::Duration};

use futures_util::future::join;
use tokio::sync::{Notify, oneshot, watch};
use veyvox_client::time::{sleep, timeout};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::future_to_promise;
use web_sys::{
    Event, Response, ServiceWorker, ServiceWorkerContainer, ServiceWorkerState, Window,
    js_sys::{Array, Function, Object, Promise, Reflect},
};

use super::{Listener, begin, done, workers};

const WORKER: &str = "/sw.js";
const SCOPE: &str = "/";
/// The page as the worker keeps it, and what says in it of which version it is.
const PAGE: &str = "/index.html";
const ASSETS: &str = "data-assets";
/// The page before this one used it as well.
const LOCK: &str = "veyvox-voice-session";
/// How often to look for a new version.
const PAUSE: Duration = Duration::from_mins(1);
/// How long to look for one that somebody is waiting for.
const PATIENCE: Duration = Duration::from_secs(20);

/// Keeps the page new for as long as it is open. `calls` says whether this tab is in one.
pub(super) fn follow(window: Window, calls: watch::Receiver<bool>) {
    let locked = calls.clone();
    if let Some(locks) = Locks::of(&window) {
        begin(hold_lock(locks, locked));
    }
    begin(async move {
        if let Err(error) = keep_new(&window, calls).await {
            tracing::warn!(?error, "the page does not get new by itself");
        }
    });
}

async fn keep_new(window: &Window, mut calls: watch::Receiver<bool>) -> Result<(), JsValue> {
    let Some(container) = workers::container(window) else {
        return Ok(());
    };
    let mut keeper = container.controller();
    let registration = workers::register(&container, WORKER, SCOPE).await?;
    let changed = Rc::new(Notify::new());
    let told = Rc::clone(&changed);
    let _controlled = Listener::new(&container, "controllerchange", move |_: Event| {
        told.notify_one();
    })?;
    let (found, told) = (registration.clone(), Rc::clone(&changed));
    let _found = Listener::new(&registration, "updatefound", move |_: Event| {
        if let Some(new) = found.installing() {
            let told = Rc::clone(&told);
            begin(async move {
                let _ = workers::left(&new, ServiceWorkerState::Installing).await;
                told.notify_one();
            });
        }
    })?;

    let mut is_old = false;
    loop {
        let now = container.controller();
        if now != keeper {
            // Another worker does not mean another page: a new page can be here before its worker.
            is_old = !is_newest(window).await;
            keeper = now;
        }
        if !*calls.borrow_and_update() {
            if is_old {
                return window.location().reload();
            }
            if let Some(new) = registration.waiting() {
                replace(window, new, &calls).await;
            }
        }
        tokio::select! {
            () = changed.notified() => {}
            gone = calls.changed() => {
                if gone.is_err() {
                    return Ok(());
                }
            }
            () = sleep(PAUSE) => {
                if window.navigator().on_line() {
                    // Without a connection it is tried again.
                    let _ = done(registration.update()?).await;
                }
            }
        }
    }
}

/// Whether the worker that looks after the page keeps this very version. If nobody can say it,
/// nothing is loaded again for it.
async fn is_newest(window: &Window) -> bool {
    let own = window
        .document()
        .and_then(|document| document.document_element())
        .and_then(|page| page.get_attribute(ASSETS));
    let Some(own) = own else {
        return true;
    };
    match kept_page(window).await {
        Ok(page) => is_of_version(&page, &own),
        Err(error) => {
            tracing::warn!(?error, "nobody knows which version of the page is kept");
            true
        }
    }
}

async fn kept_page(window: &Window) -> Result<String, JsValue> {
    let answer: Response = done(window.fetch_with_str(PAGE)).await?.dyn_into()?;
    let page = done(answer.text()?).await?;
    Ok(page.as_string().unwrap_or_default())
}

fn is_of_version(page: &str, assets: &str) -> bool {
    page.contains(&format!("{ASSETS}=\"{assets}\""))
}

/// Lets a new version take over, unless a tab is in a call. Then it is tried again later.
async fn replace(window: &Window, new: ServiceWorker, calls: &watch::Receiver<bool>) {
    let calls = calls.clone();
    let task = move || {
        if !*calls.borrow() {
            take_over(&new);
        }
    };
    let Some(locks) = Locks::of(window) else {
        task();
        return;
    };
    let task = RefCell::new(Some(task));
    let granted = Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |lock: JsValue| {
        if !lock.is_null()
            && let Some(task) = task.take()
        {
            task();
        }
        JsValue::UNDEFINED
    });
    let asked = locks.request(("ifAvailable", true.into()), granted.as_ref());
    if let Err(error) = asked.await {
        tracing::warn!(?error, "a new version of the page waits");
    }
}

fn take_over(new: &ServiceWorker) {
    let message = Object::new();
    let _ = Reflect::set(&message, &"type".into(), &"SKIP_WAITING".into());
    let _ = new.post_message(&message);
}

/// `navigator.locks`, which `web-sys` does not know yet.
struct Locks(JsValue);

impl Locks {
    fn of(window: &Window) -> Option<Self> {
        let locks = Reflect::get(&window.navigator(), &"locks".into()).ok()?;
        locks.is_object().then_some(Self(locks))
    }

    /// Asks for the lock. It is held for as long as what `granted` gives takes.
    async fn request(&self, option: (&str, JsValue), granted: &JsValue) -> Result<(), JsValue> {
        let options = Object::new();
        Reflect::set(&options, &option.0.into(), &option.1)?;
        let request: Function = Reflect::get(&self.0, &"request".into())?.dyn_into()?;
        let asked = request.apply(&self.0, &Array::of3(&LOCK.into(), &options, granted))?;
        done(asked.dyn_into()?).await.map(drop)
    }
}

/// Holds the lock while this tab is in a call.
async fn hold_lock(locks: Locks, mut calls: watch::Receiver<bool>) {
    while calls.wait_for(|is_in_one| *is_in_one).await.is_ok() {
        let (end, ended) = oneshot::channel::<()>();
        let ended = RefCell::new(Some(ended));
        let held = Closure::<dyn FnMut(JsValue) -> Promise>::new(move |_: JsValue| {
            let ended = ended.take();
            future_to_promise(async move {
                if let Some(ended) = ended {
                    let _ = ended.await;
                }
                Ok(JsValue::UNDEFINED)
            })
        });
        let asked = locks.request(("mode", "shared".into()), held.as_ref());
        let until = async {
            let over = calls.wait_for(|is_in_one| !is_in_one).await.is_err();
            let _ = end.send(());
            over
        };
        let (_, over) = join(asked, until).await;
        if over {
            break;
        }
    }
}

/// Loads the newest version of the page, at once: somebody asked for it, and this one may not
/// work any more with the server.
pub(super) async fn renew(window: &Window) {
    if let Some(container) = workers::container(window) {
        let _ = timeout(PATIENCE, fetch_newest(&container)).await;
    }
    let _ = window.location().reload();
}

async fn fetch_newest(container: &ServiceWorkerContainer) -> Result<(), JsValue> {
    let registration = workers::register(container, WORKER, SCOPE).await?;
    done(registration.update()?).await?;
    if let Some(new) = registration.installing() {
        workers::left(&new, ServiceWorkerState::Installing).await?;
    }
    if let Some(new) = registration.waiting() {
        take_over(&new);
        while matches!(
            workers::left(&new, new.state()).await?,
            ServiceWorkerState::Installed | ServiceWorkerState::Activating
        ) {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_says_of_which_version_it_is() {
        let page = r#"<html lang="en" data-assets="/assets/0123">"#;

        assert!(is_of_version(page, "/assets/0123"));
        assert!(!is_of_version(page, "/assets/012"));
        assert!(!is_of_version(page, "/assets/4567"));
    }
}
