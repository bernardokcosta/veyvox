//! The program that shows games and players of other sites, and its pictures in this window.
//!
//! [`shelf`] finds it, [`keeper`] starts and ends it, and [`hands`] is what the window does
//! with the mouse and the keyboard for it. See `docs/systems/games-platform.md`.

mod hands;
mod keeper;
mod shelf;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use dioxus::prelude::*;
use dioxus_native::winit::window::Window;
use tokio::{
    sync::{Mutex as Turn, mpsc},
    task::JoinHandle,
};
use veyvox_native::{
    moving::{Easel, Gallery, Picture},
    programs::WAITING,
};
use veyvox_pages::engine::{PageId, PageOrder, Presentation};
use veyvox_platform::power::Awake;
use veyvox_ui::{Fit, Hold, Pages, PagesNews, Wait};

use self::keeper::{Keeper, Told};
pub(crate) use self::{hands::Hands, shelf::Shelf};

/// The program that shows pages. It is started when the first one is opened.
pub(crate) struct Reader {
    tell: mpsc::Sender<Told>,
    news: Rc<Turn<mpsc::Receiver<PagesNews>>>,
    say: mpsc::Sender<PagesNews>,
    gallery: Gallery<PageId>,
    easel: Rc<RefCell<Easel<PageId>>>,
    hands: Rc<Hands>,
    awake: RefCell<Option<Awake>>,
    keeper: JoinHandle<()>,
}

impl Reader {
    /// Needs a tokio runtime. As with calls it is only known later whether pictures can come
    /// from the graphics card, unless there is none for sure. Then a script plays the app,
    /// and nobody hears anything.
    pub(crate) fn new(has_card: bool, shelf: Shelf) -> Self {
        let (tell, told) = mpsc::channel(WAITING);
        let (say, news) = mpsc::channel(WAITING);
        let gallery = Gallery::default();
        let own = tell.clone();
        let give_up_card = Rc::new(move || {
            // Without room nothing works anyway.
            let _ = own.try_send(Told::GiveUpCard);
        });
        let of_hands = tell.clone();
        let keeper = Keeper::new(told, say.clone(), gallery.clone(), shelf, has_card);
        Self {
            tell,
            say,
            news: Rc::new(Turn::new(news)),
            easel: Rc::new(RefCell::new(Easel::new(gallery.clone(), give_up_card))),
            gallery,
            hands: Hands::new(move |order| give(&of_hands, order)),
            awake: RefCell::default(),
            keeper: tokio::spawn(keeper.keep()),
        }
    }

    /// Says in which window pages are.
    pub(crate) fn set_window(&self, window: &Arc<dyn Window>) {
        self.hands.set_window(window);
        let window = Arc::clone(window);
        self.gallery
            .on_picture(Box::new(move || window.request_redraw()));
    }

    /// What hears the window before the app does.
    pub(crate) fn hands(&self) -> Rc<Hands> {
        Rc::clone(&self.hands)
    }
}

fn give(tell: &mpsc::Sender<Told>, order: PageOrder) {
    if tell.try_send(Told::Order(order)).is_err() {
        tracing::error!("the program for pages takes no orders");
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // The program goes with it.
        self.keeper.abort();
    }
}

impl Pages for Reader {
    fn order(&self, order: PageOrder) {
        give(&self.tell, order);
    }

    fn next(&self) -> Wait<PagesNews> {
        let news = Rc::clone(&self.news);
        Box::pin(async move {
            match news.lock().await.recv().await {
                Some(news) => news,
                // The app is about to end.
                None => std::future::pending().await,
            }
        })
    }

    fn view(&self, page: PageId) -> Element {
        let easel = Rc::clone(&self.easel);
        rsx! {
            Picture { key: "{page:?}", easel, subject: page, fit: Fit::Whole, is_mirrored: false }
        }
    }

    fn needs_input(&self) -> bool {
        true
    }

    // The Chromium that CEF is published with has neither.
    fn has_every_codec(&self) -> bool {
        false
    }

    fn written(&self) -> Option<String> {
        self.hands.written()
    }

    fn hold_mouse(&self, hold: Option<Hold>) {
        self.hands.hold(hold);
    }

    // The app hears the keyboard, and keeps it itself.
    fn keep_focus(&self, _page: PageId, _is_wanted: bool) {}

    fn present(&self, wanted: Presentation) {
        let mut awake = self.awake.borrow_mut();
        if wanted.keep_awake != awake.is_some() {
            *awake = wanted.keep_awake.then(|| Awake::new("Veyvox")).flatten();
        }
        // Nobody turns this screen, and the app needs no more of it than its window.
        let presented = Presentation {
            is_immersive: wanted.is_immersive,
            keep_awake: awake.is_some(),
            ..Presentation::default()
        };
        if self.say.try_send(PagesNews::Presented(presented)).is_err() {
            tracing::error!("the app hears nothing of pages");
        }
    }
}
