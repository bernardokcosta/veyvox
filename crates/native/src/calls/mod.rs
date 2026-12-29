//! The program that carries calls, and its pictures in this window.

mod line;
#[cfg(feature = "stage")]
mod quiet;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use dioxus::prelude::*;
use tokio::{
    sync::{Mutex as Turn, mpsc},
    task::JoinHandle,
};
use veyvox_call::engine::{EngineNews, EngineOrder, View};
use veyvox_link::process::News;
use veyvox_ui::{Engine, EngineCall, Fit, Wait};

use self::line::Line;
use crate::{
    moving::{Easel, Gallery, Picture},
    programs::Run,
};

/// News that wait for the user interface.
const NEWS: usize = 4096;

/// The program that carries calls. It runs from the first time that somebody needs it.
pub struct Calls {
    line: Arc<Line>,
    gallery: Gallery<View>,
    easel: Rc<RefCell<Easel<View>>>,
    news: Rc<Turn<mpsc::Receiver<EngineCall>>>,
    tell: mpsc::Sender<EngineCall>,
    keeper: RefCell<Option<JoinHandle<()>>>,
    run: Run<EngineOrder, EngineNews>,
    uptime: fn() -> Duration,
    /// Whether a script plays the app: nobody hears it then.
    #[cfg(feature = "stage")]
    is_quiet: bool,
    #[cfg(feature = "stage")]
    pretended: RefCell<veyvox_call::engine::Setup>,
}

impl Calls {
    /// Whether pictures can be had from the graphics card is only known when the first one is
    /// drawn, unless there is no card for sure. `uptime` says for how long the computer runs,
    /// also while it sleeps.
    #[must_use]
    pub fn new(
        has_card: bool,
        run: Run<EngineOrder, EngineNews>,
        uptime: fn() -> Duration,
    ) -> Self {
        let (tell, news) = mpsc::channel(NEWS);
        let line = Arc::new(Line::new(has_card));
        let gallery = Gallery::default();
        let own = Arc::clone(&line);
        let easel = Easel::new(gallery.clone(), Rc::new(move || own.give_up_card()));
        Self {
            easel: Rc::new(RefCell::new(easel)),
            line,
            gallery,
            news: Rc::new(Turn::new(news)),
            tell,
            keeper: RefCell::default(),
            run,
            uptime,
            #[cfg(feature = "stage")]
            is_quiet: !has_card,
            #[cfg(feature = "stage")]
            pretended: RefCell::default(),
        }
    }

    /// Says how to have the window drawn again. It is asked for from another thread.
    pub fn on_picture(&self, redraw: impl Fn() + Send + Sync + 'static) {
        self.gallery.on_picture(Box::new(redraw));
    }

    fn start(&self) {
        let mut keeper = self.keeper.borrow_mut();
        if keeper.is_some() {
            return;
        }
        let (tell, news) = mpsc::channel(NEWS);
        let Some(running) = (self.run)(tell) else {
            tracing::error!("the program for calls is not there");
            return;
        };
        let hears = hear(
            news,
            Arc::clone(&self.line),
            self.gallery.clone(),
            self.tell.clone(),
        );
        *keeper = Some(tokio::spawn(async move {
            // Neither ends before this is stopped.
            tokio::join!(running, hears);
        }));
    }
}

impl Drop for Calls {
    fn drop(&mut self) {
        // The program goes with it.
        if let Some(keeper) = self.keeper.borrow_mut().take() {
            keeper.abort();
        }
    }
}

/// Hands on what the program says. Pictures go straight to the window.
async fn hear(
    mut news: mpsc::Receiver<News<EngineOrder, EngineNews>>,
    line: Arc<Line>,
    gallery: Gallery<View>,
    tell: mpsc::Sender<EngineCall>,
) {
    while let Some(news) = news.recv().await {
        let call = match news {
            News::Started(orders) => {
                line.connect(orders);
                continue;
            }
            News::Ended => {
                line.lose();
                gallery.clear();
                EngineCall::Ended
            }
            News::Said(EngineNews::Pictures(views)) => {
                gallery.picture(&views);
                continue;
            }
            News::Said(news) => {
                if let EngineNews::Placed(view, ref place) = news {
                    gallery.place(view, place.as_ref());
                }
                EngineCall::Said(news)
            }
        };
        if tell.send(call).await.is_err() {
            return;
        }
    }
}

impl Engine for Calls {
    fn uptime(&self) -> Duration {
        (self.uptime)()
    }

    fn order(&self, order: EngineOrder) {
        #[cfg(feature = "stage")]
        let Some(order) = self.quiet(order) else {
            return;
        };
        if line::is_work(&order) {
            self.start();
        }
        if self.keeper.borrow().is_some() {
            self.line.say(order);
        }
    }

    fn next(&self) -> Wait<EngineCall> {
        let (news, line) = (Rc::clone(&self.news), Arc::clone(&self.line));
        Box::pin(async move {
            let Some(call) = news.lock().await.recv().await else {
                // This has the other end, so it does not happen.
                return std::future::pending().await;
            };
            if call == EngineCall::Ended {
                line.begin_anew();
            }
            call
        })
    }

    fn pictures(&self, view: View, fit: Fit, is_mirrored: bool) -> Element {
        let easel = Rc::clone(&self.easel);
        rsx! {
            Picture { key: "{view:?}", easel, subject: view, fit, is_mirrored }
        }
    }
}
