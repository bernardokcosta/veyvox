//! The keyboard on the screen of a phone. Some browsers make the page smaller for it, others
//! only cover the page, and say so late or never.

use std::{cell::Cell, rc::Rc, time::Duration};

use tokio::sync::watch;
use veyvox_client::time::{Instant, sleep};
use veyvox_ui::ScreenKeyboard;
use wasm_bindgen::JsValue;
use web_sys::{Document, Event, VisualViewport, Window};

use super::{begin, field, listener::Listener};

/// It is on its way for no longer than this.
const MOVING: Duration = Duration::from_millis(600);
const OFTEN: Duration = Duration::from_millis(32);

/// What the keyboard leaves of a window that is `whole` pixels high.
fn room(whole: f64, top: f64, height: f64) -> Option<f64> {
    (whole - (top + height) > 1.0).then_some(height)
}

struct Watcher {
    window: Window,
    document: Document,
    seen: VisualViewport,
    keyboard: watch::Sender<ScreenKeyboard>,
    /// Until when to look often. `None` if nobody does.
    until: Cell<Option<Instant>>,
}

impl Watcher {
    fn look(&self) {
        let whole = self.window.inner_height().ok().and_then(|it| it.as_f64());
        let element = self.document.active_element();
        let now = ScreenKeyboard {
            room: whole.and_then(|whole| room(whole, self.seen.offset_top(), self.seen.height())),
            is_writing: element.is_some_and(|element| field::is_one(&element)),
        };
        self.keyboard.send_if_modified(|before| {
            let is_other = *before != now;
            *before = now;
            is_other
        });
    }

    fn look_for_a_while(self: &Rc<Self>) {
        if self.until.replace(Some(Instant::now() + MOVING)).is_some() {
            return;
        }
        let this = Rc::clone(self);
        begin(async move {
            while this.until.get().is_some_and(|until| Instant::now() < until) {
                this.look();
                sleep(OFTEN).await;
            }
            this.until.set(None);
            this.look();
        });
    }
}

pub(super) fn listen(
    window: &Window,
    document: &Document,
    keyboard: &watch::Sender<ScreenKeyboard>,
) -> Result<(), JsValue> {
    // Old browsers do not say what they show of the page.
    let Some(seen) = window.visual_viewport() else {
        return Ok(());
    };
    let watcher = Rc::new(Watcher {
        window: window.clone(),
        document: document.clone(),
        seen: seen.clone(),
        keyboard: keyboard.clone(),
        until: Cell::new(None),
    });
    for event in ["resize", "scroll"] {
        let watcher = Rc::clone(&watcher);
        Listener::new(&seen, event, move |_: Event| watcher.look())?.forever();
    }
    for event in ["focusin", "focusout"] {
        let watcher = Rc::clone(&watcher);
        Listener::new(window, event, move |_: Event| watcher.look_for_a_while())?.forever();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_leaves_the_part_above_it() {
        assert_eq!(room(844.0, 0.0, 508.0), Some(508.0));
        assert_eq!(room(844.0, 0.0, 844.0), None);
        // The page was moved up, and its end is seen.
        assert_eq!(room(844.0, 336.0, 508.0), None);
    }
}
