//! How the call is looked at. It stays so while one is elsewhere in the app.

use dioxus::prelude::*;

use super::{
    tiles::{Arrangement, TileKey},
    use_call,
};
use crate::host::use_host;

/// What is large, where the tiles are, and what is open beside them.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    /// The one tile that is looked at.
    pub(crate) focus: Signal<Option<TileKey>>,
    pub(crate) arrangement: Signal<Arrangement>,
    pub(crate) has_chat: Signal<bool>,
    /// Whether the call covers the whole screen.
    pub(crate) is_full: Signal<bool>,
    /// Whether a game or a player does, by itself.
    pub(crate) has_page: Signal<bool>,
    /// Whether the small window over the rest of the app was closed.
    pub(crate) is_put_away: Signal<bool>,
    /// What the next call begins with, for who goes there to see it.
    first: Signal<Option<TileKey>>,
}

pub(crate) fn use_look_provider() -> Look {
    let look = use_context_provider(|| Look {
        focus: Signal::new(None),
        arrangement: Signal::new(Arrangement::default()),
        has_chat: Signal::new(false),
        is_full: Signal::new(false),
        has_page: Signal::new(false),
        is_put_away: Signal::new(false),
        first: Signal::new(None),
    });
    let host = use_host();
    use_effect(move || host.set_full_screen((look.is_full)() || (look.has_page)()));
    look
}

pub(crate) fn use_look() -> Look {
    use_context()
}

/// Every call begins as if there was none before.
pub(crate) fn use_look_of_call() {
    let look = use_look();
    let room = use_call(|session| session.room().map(|room| room.id));
    use_effect(use_reactive!(|room| {
        let _ = room;
        look.begin();
    }));
}

impl Look {
    /// Looks at one tile of this call.
    pub(crate) fn look_at(mut self, key: TileKey) {
        self.focus.set(Some(key));
    }

    /// Looks at one tile of the call that is about to begin.
    pub(crate) fn look_at_first(mut self, key: TileKey) {
        self.first.set(Some(key));
    }

    /// Another call, or none: nothing of the last one counts.
    pub(crate) fn begin(mut self) {
        let first = self.first.take();
        self.focus.set(first);
        self.arrangement.set(Arrangement::default());
        self.is_put_away.set(false);
        if *self.is_full.peek() {
            self.is_full.set(false);
        }
    }

    /// Leaves the whole screen, if a page or the call covers it.
    pub(crate) fn escape(self) -> bool {
        let mut covers = [self.has_page, self.is_full].into_iter();
        let cover = covers.find(|it| *it.peek());
        if let Some(mut cover) = cover {
            cover.set(false);
        }
        cover.is_some()
    }

    /// Shows one tile on the whole screen, or ends that.
    pub(crate) fn fill_with(mut self, key: TileKey) {
        if *self.is_full.peek() && *self.focus.peek() == Some(key) {
            self.is_full.set(false);
        } else {
            self.focus.set(Some(key));
            self.is_full.set(true);
        }
    }
}
