//! The keyboard of the screen.

use std::sync::Arc;

use blitz_dom::FocussedText;
use parking_lot::Mutex;
use tokio::sync::watch;
use veyvox_java::{Field, Purpose, Question, bridge};
use veyvox_ui::ScreenKeyboard;

use crate::{
    text::{Exchange, Written},
    window::Edit,
};

/// What makes a field another one for the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
struct About {
    node: blitz_dom::NodeId,
    purpose: Purpose,
    is_long: bool,
}

/// It writes in one field at a time.
#[derive(Debug, Clone)]
pub(crate) struct Keyboard {
    exchange: Arc<Mutex<Exchange<About>>>,
    state: watch::Sender<ScreenKeyboard>,
}

impl Keyboard {
    /// The one that every window tells what somebody writes in.
    pub(crate) fn new() -> Self {
        let this = Self {
            exchange: Arc::default(),
            state: watch::Sender::default(),
        };
        blitz_shell::set_screen_keyboard(Box::new(this.clone()));
        this
    }

    pub(crate) fn state(&self) -> watch::Receiver<ScreenKeyboard> {
        self.state.subscribe()
    }

    /// What it made of the text. `None` if the page has another one by now.
    pub(crate) fn wrote(&self, edit: Edit) -> Option<Written> {
        let mut exchange = self.exchange.lock();
        exchange.keyboard_has(edit.round, edit.text, edit.selection)
    }

    /// It leaves this much of the height.
    pub(crate) fn set_room(&self, room: Option<f64>) {
        self.state.send_if_modified(|state| {
            let has_changed = state.room != room;
            state.room = room;
            has_changed
        });
    }
}

impl blitz_shell::ScreenKeyboard for Keyboard {
    fn writes_in(&self, field: Option<FocussedText>) {
        let is_writing = field.is_some();
        let now = field.map(|field| {
            let about = About {
                node: field.node,
                purpose: purpose(field.purpose.as_deref()),
                is_long: field.is_multiline,
            };
            let written = Written {
                text: field.text,
                selection: field.selection,
            };
            (about, written)
        });
        let Some(round) = self.exchange.lock().page_has(now.clone()) else {
            return;
        };
        bridge::order(&Question::Field {
            field: now.as_ref().map(|(about, written)| Field {
                round,
                text: &written.text,
                selection: written.for_java(),
                purpose: about.purpose,
                is_long: about.is_long,
            }),
        });
        self.state.send_if_modified(|state| {
            let has_changed = state.is_writing != is_writing;
            state.is_writing = is_writing;
            has_changed
        });
    }

    fn is_wanted(&self) {
        bridge::order(&Question::ShowKeyboard);
    }
}

/// What a page calls it.
fn purpose(word: Option<&str>) -> Purpose {
    match word {
        Some("password") => Purpose::Password,
        Some("email") => Purpose::Email,
        Some("url") => Purpose::Address,
        Some("numeric" | "decimal" | "number" | "tel") => Purpose::Number,
        Some("search") => Purpose::Search,
        _ => Purpose::Text,
    }
}
