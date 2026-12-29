//! Going back in the browser.
//!
//! On a phone that closes what lies on top: a menu, a window, a screen. For each of them
//! there has to be an entry in the history of the browser, or it would leave the page. Every
//! entry says how much is open there; its address is that of the place in the app.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use veyvox_client::time::sleep;
use veyvox_ui::Call;
use wasm_bindgen::JsValue;
use web_sys::{Location, PopStateEvent, Window, js_sys::Reflect};

use super::{begin, listener::Listener, news::News, path};

/// The interface closes something within this time, or does not want to.
const CLOSING: Duration = Duration::from_millis(400);
/// What an entry says how much is open there.
const DEPTH: &str = "depth";

/// What to do with the history next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    /// An entry more.
    Push,
    /// So many entries back.
    Back(usize),
}

/// What it means that the browser is at another entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Came {
    /// This module went there.
    Expected,
    /// Somebody went back, and so many things are to close.
    Closing(usize),
    /// Somebody went back or forth between places.
    Elsewhere,
    /// Somebody went forth to what is closed already.
    Forward,
}

/// How much is open, and what the history says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Steps {
    wanted: usize,
    now: usize,
    /// The browser is on its way back, because this asked it to.
    is_going: bool,
}

impl Steps {
    fn next(&mut self) -> Option<Move> {
        if self.is_going || self.now == self.wanted {
            return None;
        }
        if self.now < self.wanted {
            self.now += 1;
            return Some(Move::Push);
        }
        self.is_going = true;
        Some(Move::Back(self.now - self.wanted))
    }

    fn came(&mut self, depth: usize) -> Came {
        let before = std::mem::replace(&mut self.now, depth);
        if std::mem::take(&mut self.is_going) {
            Came::Expected
        } else if depth < before {
            Came::Closing(before - depth)
        } else if depth > before {
            Came::Forward
        } else {
            Came::Elsewhere
        }
    }
}

pub(super) struct History {
    browser: web_sys::History,
    steps: Cell<Steps>,
    /// The address that the interface shows.
    shown: RefCell<String>,
    /// Something changed, and is looked at soon.
    is_due: Cell<bool>,
}

impl History {
    pub(super) fn of(window: &Window) -> Result<Rc<Self>, JsValue> {
        let history = window.history()?;
        // The page may have been loaded again with something open.
        let now = history.state().map_or(0, |state| depth(&state));
        Ok(Rc::new(Self {
            browser: history,
            steps: Cell::new(Steps {
                now,
                ..Steps::default()
            }),
            shown: RefCell::new(path(&window.location())),
            is_due: Cell::new(false),
        }))
    }

    pub(super) fn listen(self: &Rc<Self>, window: &Window, news: &Rc<News>) -> Result<(), JsValue> {
        let (this, news, location) = (Rc::clone(self), Rc::clone(news), window.location());
        Listener::new(window, "popstate", move |event: PopStateEvent| {
            this.came(depth(&event.state()), &location, &news);
        })?
        .forever();
        Ok(())
    }

    pub(super) fn show(&self, path: &str, is_step: bool) {
        path.clone_into(&mut self.shown.borrow_mut());
        let now = self.steps.get().now;
        self.write(now, is_step);
    }

    pub(super) fn set_depth(self: &Rc<Self>, depth: usize) {
        self.change(|steps| steps.wanted = depth);
        self.sync();
    }

    fn change<T>(&self, change: impl FnOnce(&mut Steps) -> T) -> T {
        let mut steps = self.steps.get();
        let result = change(&mut steps);
        self.steps.set(steps);
        result
    }

    /// Writes the entry that the browser is at, or one more.
    fn write(&self, depth: usize, is_new: bool) {
        let state = web_sys::js_sys::Object::new();
        #[expect(clippy::cast_precision_loss, reason = "nobody opens so much")]
        let number = JsValue::from(depth as f64);
        let _ = Reflect::set(&state, &DEPTH.into(), &number);
        let shown = self.shown.borrow();
        let done = if is_new {
            self.browser.push_state_with_url(&state, "", Some(&shown))
        } else {
            self.browser
                .replace_state_with_url(&state, "", Some(&shown))
        };
        if let Err(error) = done {
            tracing::warn!(?error, "the address stays as it is");
        }
    }

    /// Makes the history right, once everything that belongs together has changed: a menu
    /// that closes and a window that opens for it are no step back.
    fn sync(self: &Rc<Self>) {
        if self.is_due.replace(true) {
            return;
        }
        let this = Rc::clone(self);
        begin(async move {
            sleep(Duration::ZERO).await;
            this.is_due.set(false);
            while let Some(next) = this.change(Steps::next) {
                match next {
                    Move::Push => this.write(this.steps.get().now, true),
                    Move::Back(count) => {
                        let count = i32::try_from(count).unwrap_or(i32::MAX);
                        let _ = this.browser.go_with_delta(-count);
                    }
                }
            }
        });
    }

    fn came(self: &Rc<Self>, depth: usize, location: &Location, news: &News) {
        let now = path(location);
        match self.change(|steps| steps.came(depth)) {
            Came::Elsewhere if now != *self.shown.borrow() => {
                self.shown.replace(now.clone());
                news.tell(Call::Went(now));
                return;
            }
            Came::Closing(count) => {
                for _ in 0..count {
                    news.tell(Call::Back);
                }
                let this = Rc::clone(self);
                begin(async move {
                    sleep(CLOSING).await;
                    // What did not close gets its entry again.
                    this.sync();
                });
            }
            Came::Forward | Came::Elsewhere | Came::Expected => self.sync(),
        }
        if now != *self.shown.borrow() {
            self.write(depth, false);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it was a small whole number when it was written"
)]
fn depth(state: &JsValue) -> usize {
    let depth = Reflect::get(state, &DEPTH.into()).ok();
    depth.and_then(|depth| depth.as_f64()).unwrap_or(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(steps: &mut Steps) -> Vec<Move> {
        std::iter::from_fn(|| steps.next()).collect()
    }

    #[test]
    fn whatever_opens_gets_an_entry() {
        let mut steps = Steps {
            wanted: 2,
            ..Steps::default()
        };

        assert_eq!(moves(&mut steps), [Move::Push, Move::Push]);
        assert_eq!(steps.now, 2);
    }

    #[test]
    fn what_was_closed_in_the_page_goes_back_by_itself() {
        let mut steps = Steps {
            wanted: 0,
            now: 2,
            is_going: false,
        };

        assert_eq!(moves(&mut steps), [Move::Back(2)]);
        assert_eq!(steps.came(0), Came::Expected);
        assert_eq!(moves(&mut steps), []);
    }

    #[test]
    fn what_opens_while_the_browser_goes_back_waits() {
        let mut steps = Steps {
            wanted: 0,
            now: 1,
            is_going: false,
        };
        assert_eq!(moves(&mut steps), [Move::Back(1)]);

        steps.wanted = 1;
        assert_eq!(moves(&mut steps), []);
        steps.came(0);
        assert_eq!(moves(&mut steps), [Move::Push]);
    }

    #[test]
    fn going_back_closes_as_much_as_was_skipped() {
        let mut steps = Steps {
            wanted: 3,
            now: 3,
            is_going: false,
        };

        assert_eq!(steps.came(1), Came::Closing(2));
        // The interface kept one of them.
        steps.wanted = 2;
        assert_eq!(moves(&mut steps), [Move::Push]);
    }

    #[test]
    fn places_and_closed_things_are_told_apart() {
        let mut steps = Steps::default();

        assert_eq!(steps.came(0), Came::Elsewhere);
        assert_eq!(steps.came(1), Came::Forward);
        assert_eq!(moves(&mut steps), [Move::Back(1)]);
    }
}
