//! What happens outside of the interface, and telling somebody who looks elsewhere.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use tokio::sync::Notify;
use veyvox_ui::Call;
use wasm_bindgen::JsCast as _;
use web_sys::{
    Navigator,
    js_sys::{Function, Reflect},
};

use super::begin;

/// What happened and nobody heard yet.
#[derive(Default)]
pub(super) struct News {
    calls: RefCell<VecDeque<Call>>,
    came: Notify,
}

impl News {
    /// The same twice in a row says nothing more.
    pub(super) fn tell(&self, call: Call) {
        let mut calls = self.calls.borrow_mut();
        if calls.back() != Some(&call) {
            calls.push_back(call);
        }
        self.came.notify_one();
    }

    pub(super) async fn next(&self) -> Call {
        loop {
            let call = self.calls.borrow_mut().pop_front();
            if let Some(call) = call {
                return call;
            }
            self.came.notified().await;
        }
    }
}

/// Only an installed app has an icon to draw on.
pub(super) fn show_waiting(navigator: &Navigator, count: u32) {
    thread_local! {
        static SHOWN: Cell<Option<u32>> = const { Cell::new(None) };
    }
    if SHOWN.replace(Some(count)) == Some(count) {
        return;
    }
    let name = if count > 0 {
        "setAppBadge"
    } else {
        "clearAppBadge"
    };
    let Ok(set) = Reflect::get(navigator, &name.into()) else {
        return;
    };
    if let Some(set) = set.dyn_ref::<Function>()
        && let Ok(done) = set.call1(navigator, &count.into())
        && let Ok(done) = done.dyn_into()
    {
        begin(async move {
            let _ = super::done(done).await;
        });
    }
}
