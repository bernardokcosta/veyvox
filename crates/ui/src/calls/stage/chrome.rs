//! What floats over a call that covers the whole screen, and goes when the mouse rests.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;

/// How long the mouse rests before everything but the pictures goes.
const REST: Duration = Duration::from_millis(2500);

/// Whether the controls over a call can be seen.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Chrome {
    is_shown: Signal<bool>,
    /// The mouse is over them: they stay.
    is_over: Signal<bool>,
    /// Goes up whenever the mouse moves.
    moves: Signal<u32>,
}

/// Shown at first, so that the way back is seen.
pub(super) fn use_chrome(is_full: ReadSignal<bool>) -> Chrome {
    let chrome = use_context_provider(|| Chrome {
        is_shown: Signal::new(false),
        is_over: Signal::new(false),
        moves: Signal::new(0),
    });
    use_effect(move || {
        if is_full() {
            chrome.show();
        }
    });
    chrome
}

impl Chrome {
    /// The mouse did something. What is over the controls says so first, with
    /// [`hold`](Self::hold).
    pub(super) fn show(mut self) {
        let turn = self.moves.peek().wrapping_add(1);
        self.moves.set(turn);
        if !*self.is_shown.peek() {
            self.is_shown.set(true);
        }
        if self.is_over.replace(false) {
            return;
        }
        spawn(async move {
            sleep(REST).await;
            if *self.moves.peek() == turn {
                self.is_shown.set(false);
            }
        });
    }

    /// The mouse is over the controls.
    pub(super) fn hold(mut self) {
        self.is_over.set(true);
    }

    pub(super) fn is_shown(self) -> bool {
        *self.is_shown.read()
    }

    /// How what floats over the pictures looks now.
    pub(super) fn class(self) -> &'static str {
        if self.is_shown() {
            "opacity-100"
        } else {
            "opacity-0 focus-within:opacity-100"
        }
    }
}
