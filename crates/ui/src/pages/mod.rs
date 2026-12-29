//! Pages of others inside the app: games, and players of other sites.
//!
//! Whoever shows one has a [`Page`]. What runs it is `veyvox-embed` on a computer, a program
//! of its own, and an iframe in a browser. See `docs/systems/games-platform.md`.

mod keyboard;
mod trouble;
mod view;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use dioxus::prelude::*;
use veyvox_pages::engine::{
    Cursor, Fact, Input, PageCanvas, PageId, PageNews, PageOrder, PageSource, Presentation, Wish,
};

pub(crate) use self::{trouble::EngineTrouble, view::PageView};
use crate::host::Wait;

const VIMEO: &str = "https://player.vimeo.com/";

/// What runs pages.
pub trait Pages {
    /// Tells it something. Comes back at once.
    fn order(&self, order: PageOrder);

    /// What happens next. Asked again after every answer, by one caller.
    fn next(&self) -> Wait<PagesNews>;

    /// A page, as large as what it is in.
    ///
    /// # Errors
    ///
    /// As for any component.
    fn view(&self, page: PageId) -> Element;

    /// Whether the app has to pass on what somebody does with the mouse and the keyboard. An
    /// iframe hears them itself, and nothing may be in front of it.
    fn needs_input(&self) -> bool;

    /// Whether pages can show films in H.264 and AAC, which a browser has a licence for.
    fn has_every_codec(&self) -> bool;

    /// What the key writes that went down last, with the accents that were typed before it.
    /// `None` if nobody knows, or if it writes nothing.
    fn written(&self) -> Option<String>;

    /// Gives a page the mouse for itself, or takes it back: it is not seen and stays where it
    /// is, and how far it is moved goes to the page as [`Input::Turn`].
    fn hold_mouse(&self, hold: Option<Hold>);

    /// Whether a page has the keyboard as long as nobody writes in the app. Only asked of who
    /// hears it without the app, see [`Self::needs_input`].
    fn keep_focus(&self, page: PageId, is_wanted: bool);

    /// Gives the game that is seen the screen as it wants it, as far as that can be. What comes
    /// of it is told with [`PagesNews::Presented`].
    fn present(&self, wanted: Presentation);
}

/// The mouse, for one page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    /// Whose it is.
    pub page: PageId,
    /// Where it waits meanwhile, in pixels of the screen from the corner of the window.
    pub x: f64,
    /// The same, down.
    pub y: f64,
}

/// What happens to pages.
#[derive(Debug, Clone, PartialEq)]
pub enum PagesNews {
    /// What the engine said.
    Said(PageNews),
    /// How far the engine itself is.
    Engine(EngineState),
    /// How the game that is seen has the screen now. If it does not have all of it any more
    /// although it should, somebody took it back.
    Presented(Presentation),
}

/// Whether pages can be shown. The engine is large, so it comes when it is needed for the
/// first time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineState {
    /// They can, or nobody tried yet.
    #[default]
    Ready,
    /// It is on its way: so many bytes are here, of so many.
    Loading {
        /// Those that are here.
        received: u64,
        /// All of them, 0 while nobody knows.
        total: u64,
    },
    /// It is here, and is put where it belongs.
    Unpacking,
    /// It cannot be had.
    Missing(Missing),
}

/// Why there is no engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// It could not be loaded. Trying again can help.
    NotLoaded,
    /// There is none for this version of the app, or not for this computer.
    NotMade,
    /// The disk is full, or cannot be written.
    NoRoom,
    /// It does not start here.
    Broken,
}

/// Every page that is open, and the way to what runs them.
#[derive(Clone)]
pub(crate) struct Library {
    pages: Rc<dyn Pages>,
    /// Whoever shows a page hears of it.
    showing: Rc<RefCell<HashMap<PageId, Callback<PageNews>>>>,
    last: Rc<Cell<u32>>,
    engine: Signal<EngineState>,
    presented: Signal<Presentation>,
}

impl PartialEq for Library {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.showing, &other.showing)
    }
}

/// Lets pages be shown from here on.
pub(crate) fn use_library_provider() -> Library {
    let pages: Rc<dyn Pages> = use_context();
    let library = use_context_provider(|| Library {
        pages,
        showing: Rc::default(),
        last: Rc::default(),
        engine: Signal::new(EngineState::default()),
        presented: Signal::new(Presentation::default()),
    });
    let listener = library.clone();
    use_future(move || {
        let mut library = listener.clone();
        async move {
            loop {
                match library.pages.next().await {
                    PagesNews::Said(news) => library.hear(news),
                    PagesNews::Engine(state) => library.engine.set(state),
                    PagesNews::Presented(presented) => library.presented.set(presented),
                }
            }
        }
    });
    library
}

impl Library {
    fn hear(&self, news: PageNews) {
        let showing = self.showing.borrow().get(&news.page()).copied();
        // Without anybody it was closed while this was on its way.
        if let Some(tell) = showing {
            tell.call(news);
        }
    }

    fn open(&self, source: PageSource, tell: Callback<PageNews>) -> PageId {
        let id = PageId(self.last.get() + 1);
        self.last.set(id.0);
        self.showing.borrow_mut().insert(id, tell);
        self.pages.order(PageOrder::Open(id, source));
        id
    }

    fn close(&self, id: PageId) {
        self.showing.borrow_mut().remove(&id);
        self.pages.order(PageOrder::Close(id));
    }

    /// Whether a page of this site works here. Vimeo has its films in nothing but H.264.
    pub(crate) fn plays(&self, address: &str) -> bool {
        self.pages.has_every_codec() || !address.starts_with(VIMEO)
    }

    /// How far the engine is.
    pub(crate) fn engine(&self) -> EngineState {
        (self.engine)()
    }

    /// Whether the app hears the keyboard before a page does.
    pub(crate) fn needs_input(&self) -> bool {
        self.pages.needs_input()
    }

    pub(crate) fn present(&self, wanted: Presentation) {
        self.pages.present(wanted);
    }

    /// How the game that is seen has the screen.
    pub(crate) const fn presented(&self) -> Signal<Presentation> {
        self.presented
    }

    /// Where every page is heard from now on.
    pub(crate) fn set_speakers(&self, device: Option<String>) {
        self.pages.order(PageOrder::Speakers(device));
    }
}

/// How a page is at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a page says each of them by itself"
)]
pub(crate) struct Look {
    /// Whether there is a picture of it.
    pub(crate) is_seen: bool,
    /// It broke, or could not be shown at all.
    pub(crate) has_failed: bool,
    pub(crate) cursor: Cursor,
    /// It wants the whole screen.
    pub(crate) is_full: bool,
    /// It wants the mouse for itself.
    pub(crate) wants_mouse: bool,
}

impl Look {
    fn hear(&mut self, news: &PageNews) {
        match news {
            PageNews::Placed(_, place) => self.is_seen = place.is_some(),
            PageNews::Cursor(_, cursor) => self.cursor = *cursor,
            PageNews::FullScreen(_, is_full) => self.is_full = *is_full,
            PageNews::Grab(_, wants_mouse) => self.wants_mouse = *wants_mouse,
            PageNews::Failed(_) => {
                *self = Self {
                    has_failed: true,
                    ..Self::default()
                }
            }
            PageNews::Picture(_) | PageNews::Link(..) | PageNews::Wish(..) => {}
        }
    }
}

/// A page of somebody else, or the place for one.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Page {
    library: CopyValue<Library>,
    /// `None` until one is opened, and again after it was closed.
    id: Signal<Option<PageId>>,
    look: Signal<Look>,
    tell: CopyValue<Callback<PageNews>>,
    /// Which part of the app shows it. Another one can come before the last is gone.
    screen: CopyValue<u32>,
    /// Another number whenever it should have the keyboard.
    calls: Signal<u32>,
}

/// A place for one page, for as long as this component is there. Hears what a game wishes.
pub(crate) fn use_page(onwish: impl FnMut(Wish) + 'static) -> Page {
    let library: Library = use_context();
    let onwish = use_callback(onwish);
    let host = crate::host::use_host();
    let page = use_hook(|| {
        let mut look = Signal::new(Look::default());
        let tell = Callback::new(move |news: PageNews| {
            let before = *look.peek();
            let mut next = before;
            next.hear(&news);
            if next != before {
                look.set(next);
            }
            match news {
                PageNews::Wish(_, wish) => onwish.call(wish),
                PageNews::Link(_, address) => host.open_link(&address),
                _ => {}
            }
        });
        Page {
            library: CopyValue::new(library),
            id: Signal::new(None),
            look,
            tell: CopyValue::new(tell),
            screen: CopyValue::new(0),
            calls: Signal::new(0),
        }
    });
    use_drop(move || page.end());
    page
}

impl Page {
    pub(crate) fn look(self) -> Look {
        *self.look.read()
    }

    /// Whether there is one.
    pub(crate) fn is_open(self) -> bool {
        self.id.read().is_some()
    }

    /// The same for whoever is not drawn.
    pub(crate) fn is_there(self) -> bool {
        self.id.peek().is_some()
    }

    /// Shows another one in place of the last.
    pub(crate) fn open(mut self, source: PageSource) {
        self.close();
        self.look.set(Look::default());
        let tell = *self.tell.peek();
        let id = self.library.peek().open(source, tell);
        self.id.set(Some(id));
    }

    pub(crate) fn close(mut self) {
        self.end();
        if self.id.peek().is_some() {
            self.id.set(None);
        }
    }

    fn end(self) {
        let id = *self.id.peek();
        if let Some(id) = id {
            self.library.peek().close(id);
        }
    }

    pub(crate) fn order(self, order: impl FnOnce(PageId) -> PageOrder) {
        let id = *self.id.peek();
        if let Some(id) = id {
            self.library.peek().pages.order(order(id));
        }
    }

    pub(crate) fn tell(self, fact: Fact) {
        self.order(|id| PageOrder::Fact(id, fact));
    }

    fn input(self, input: Input) {
        self.order(|id| PageOrder::Input(id, input));
    }

    /// Gives it the keyboard, if it is shown.
    pub(crate) fn focus(mut self) {
        *self.calls.write() += 1;
    }

    /// Another part of the app shows it from now on.
    fn new_screen(mut self) -> u32 {
        let number = *self.screen.peek() + 1;
        self.screen.set(number);
        number
    }

    /// Says how large a part of the app shows it.
    fn draw(self, screen: u32, canvas: Option<PageCanvas>) {
        if *self.screen.peek() == screen {
            self.order(|id| PageOrder::Draw(id, canvas));
        }
    }
}

#[cfg(test)]
mod tests {
    use veyvox_pages::engine::Place;

    use super::*;

    const PAGE: PageId = PageId(1);

    #[test]
    fn a_page_that_broke_keeps_nothing_for_itself() {
        let mut look = Look::default();
        let place = Place {
            name: "nothing".to_owned(),
            width: 2,
            height: 2,
            is_on_card: false,
        };
        look.hear(&PageNews::Placed(PAGE, Some(place)));
        look.hear(&PageNews::Cursor(PAGE, Cursor::None));
        look.hear(&PageNews::FullScreen(PAGE, true));
        look.hear(&PageNews::Grab(PAGE, true));
        assert!(look.is_seen && look.is_full && look.wants_mouse);

        look.hear(&PageNews::Failed(PAGE));

        let expected = Look {
            has_failed: true,
            ..Look::default()
        };
        assert_eq!(look, expected);
    }
}
