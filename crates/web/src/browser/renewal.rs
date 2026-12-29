//! New versions of the page.
//!
//! `sw.js` keeps the page, and a new one waits until this says that it may take over: the page
//! has to be loaded again then, which ends a call. So that happens only while nobody is in one,
//! neither here nor in another tab. Which tabs are is known by a lock that each of them holds.

use std::{cell::RefCell, rc::Rc, time::Duration};

use futures_util::future::join;
use tokio::sync::{Notify, oneshot, watch};
use veyvox_client::time::{sleep, timeout};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::future_to_promise;
use web_sys::{
    Event, ServiceWorker, ServiceWorkerContainer, ServiceWorkerRegistration, ServiceWorkerState,
    Window,
    js_sys::{Array, Function, Object, Promise, Reflect},
};

use super::{Listener, begin, done, workers};

const WORKER: &str = "/sw.js";
const SCOPE: &str = "/";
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
    let mut version = Version::of_page(&container).await?;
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

    loop {
        let is_old = version.is_replaced_by(container.controller());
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

/// Which worker brought this page.
struct Version(Option<ServiceWorker>);

impl Version {
    /// One that was loaded past the worker, as with Shift and F5, is still of the version of
    /// the worker that is there.
    async fn of_page(container: &ServiceWorkerContainer) -> Result<Self, JsValue> {
        if let Some(own) = container.controller() {
            return Ok(Self(Some(own)));
        }
        let found = done(container.get_registration()).await?;
        let found = found.dyn_into::<ServiceWorkerRegistration>().ok();
        Ok(Self(found.and_then(|it| it.active())))
    }

    /// Whether the worker that looks after the page now has another one. The first there is
    /// came with this page.
    fn is_replaced_by(&mut self, now: Option<ServiceWorker>) -> bool {
        match (&self.0, now) {
            (_, None) => false,
            (Some(own), Some(now)) => *own != now,
            (None, now) => {
                self.0 = now;
                false
            }
        }
    }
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
