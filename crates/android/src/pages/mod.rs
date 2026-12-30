//! Games and players of other sites, each in a web view of the phone.
//!
//! A web view lies behind what is drawn here, which is transparent where one is seen
//! ([`Hole`]). So dialogs and buttons are in front of it as everywhere, and only this knows
//! for whom a finger is: see `Pages.java` and `Touches.java`.

mod hole;

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use dioxus::prelude::*;
use dioxus_native::NodeHandle;
use parking_lot::Mutex;
use tokio::sync::{
    Mutex as Turn,
    mpsc::{self, error::TrySendError},
};
use veyvox_game_link::{Told as OfGame, Wanted, play};
use veyvox_java::{OpenPage, Question, Told, bridge};
use veyvox_native::programs::WAITING;
use veyvox_pages::{
    bridge::Game,
    engine::{
        GamePage, Input, Orientation, PageId, PageNews, PageOrder, PageSource, Presentation, Wish,
    },
    fence::Fence,
    own::Own,
};
use veyvox_ui::{Hold, Pages, PagesNews, Wait};

use self::hole::Hole;
use crate::message;

/// What a page said and its game did not look at yet. Whoever says more than this at once
/// means no harm to anybody but themselves: the rest is left out.
const SAID: usize = 1024;
/// Our own page gets the way to the app from Java.
const ENGINE: &str = include_str!("port.js");

/// Where games listen. Java speaks to them from a thread of its own.
type Games = Arc<Mutex<HashMap<PageId, mpsc::Sender<OfGame>>>>;

/// Where a page is seen: the element, and what Java knows of its place.
struct Seen {
    element: Rc<MountedData>,
    place: Option<[i32; 4]>,
}

/// Every page that is open.
pub(crate) struct Reader {
    http: reqwest::Client,
    games: Games,
    say: mpsc::Sender<PagesNews>,
    news: Rc<Turn<mpsc::Receiver<PagesNews>>>,
    seen: Rc<RefCell<HashMap<PageId, Seen>>>,
    _listening: bridge::Listening,
}

impl Reader {
    /// Needs a tokio runtime. Games connect with this client.
    pub(crate) fn new(http: reqwest::Client) -> Self {
        let (say, news) = mpsc::channel(WAITING);
        let games = Games::default();
        let (listeners, own) = (Arc::clone(&games), say.clone());
        let listening = bridge::listen(move |told| match told {
            Told::PageSaid { page, text } => {
                if let Some((speaker, json, bytes)) = message::read(text) {
                    tell_game(
                        &listeners,
                        PageId(*page),
                        OfGame::Said(speaker, json, bytes),
                    );
                }
            }
            Told::PageLink { page, address } => {
                tell(&own, PageNews::Link(PageId(*page), address.clone()));
            }
            Told::PageFailed { page } => tell(&own, PageNews::Failed(PageId(*page))),
            _ => {}
        });
        Self {
            http,
            games,
            say,
            news: Rc::new(Turn::new(news)),
            seen: Rc::default(),
            _listening: listening,
        }
    }

    fn open(&self, id: PageId, source: PageSource) {
        let Some(fence) = Fence::around(&source) else {
            tracing::error!("a page that is never shown");
            tell(&self.say, PageNews::Failed(id));
            return;
        };
        let nonce = format!("{:032x}", rand::random::<u128>());
        let own = Own::around(&source, &fence, &nonce, ENGINE);
        // Without the end of the name an origin would be the beginning of another one.
        let guest = format!("{}/", fence.frames().trim_end_matches('/'));
        bridge::order(&Question::OpenPage(OpenPage {
            page: id.0,
            own: fence.own(),
            body: &own.body,
            policy: &own.policy,
            guest: &guest,
            is_game: matches!(source, PageSource::Game(_)),
        }));
        if let PageSource::Game(page) = source {
            self.begin(id, *page);
        }
    }

    /// Begins to listen to a game, on threads of its own.
    fn begin(&self, id: PageId, page: GamePage) {
        let Ok(server) = page.server.parse() else {
            return;
        };
        let (tell_it, told) = mpsc::channel(SAID);
        self.games.lock().insert(id, tell_it);
        let say = self.say.clone();
        tokio::spawn(play(
            Game::new(page, false),
            server,
            self.http.clone(),
            told,
            move |wanted| match wanted {
                Wanted::Page(message) => bridge::order(&Question::TellPage {
                    page: id.0,
                    text: &message::write(message),
                }),
                // A phone has no keys that do something in a call.
                Wanted::Wish(Wish::Key(..)) => {}
                Wanted::Wish(wish) => tell(&say, PageNews::Wish(id, wish)),
            },
        ));
    }

    /// Tells Java where pages are, once everything was drawn.
    pub(crate) fn follow(&self) {
        for (id, seen) in &mut *self.seen.borrow_mut() {
            let place = place(&seen.element);
            if place != seen.place {
                seen.place = place;
                bridge::order(&Question::PlacePage { page: id.0, place });
            }
        }
    }

    /// Says for which page a finger is that went down here, in pixels of the screen, if it is
    /// for one.
    pub(crate) fn give(&self, gesture: u32, x: f32, y: f32) -> bool {
        let seen = self.seen.borrow();
        if seen.is_empty() {
            return false;
        }
        let mut pages = seen.iter();
        let page = pages.find_map(|(id, seen)| is_at(&seen.element, x, y).then_some(id.0));
        bridge::order(&Question::GiveTouch { gesture, page });
        page.is_some()
    }
}

fn tell(say: &mpsc::Sender<PagesNews>, news: PageNews) {
    if say.try_send(PagesNews::Said(news)).is_err() {
        tracing::error!("the app hears nothing of pages");
    }
}

fn tell_game(games: &Games, id: PageId, told: OfGame) {
    let game = games.lock().get(&id).cloned();
    if let Some(game) = game
        && let Err(TrySendError::Full(_)) = game.try_send(told)
    {
        tracing::warn!("a game says too much");
    }
}

/// Where something is, in pixels of the screen.
#[expect(
    clippy::cast_possible_truncation,
    reason = "no screen has so many pixels"
)]
fn place(element: &MountedData) -> Option<[i32; 4]> {
    let handle = element.downcast::<NodeHandle>()?;
    let document = handle.doc();
    let place = document.get_client_bounding_rect(handle.node_id())?;
    let scale = f64::from(document.viewport().scale());
    let (left, top) = ((place.x * scale).round(), (place.y * scale).round());
    let right = ((place.x + place.width) * scale).round();
    let bottom = ((place.y + place.height) * scale).round();
    Some([
        left as i32,
        top as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    ])
}

/// Whether this is what is seen there, and nothing in front of it.
fn is_at(element: &MountedData, x: f32, y: f32) -> bool {
    let Some(handle) = element.downcast::<NodeHandle>() else {
        return false;
    };
    let document = handle.doc();
    let scale = document.viewport().scale();
    let there = document.element_from_point(x / scale, y / scale);
    there.is_some_and(|there| document.node_chain(there).contains(&handle.node_id()))
}

impl Pages for Reader {
    fn order(&self, order: PageOrder) {
        match order {
            PageOrder::Open(id, source) => self.open(id, source),
            PageOrder::Input(id, Input::Focus(has_focus)) => {
                self.keep_focus(id, has_focus);
            }
            // The web view hears and draws everything itself, and is heard where Android wants.
            PageOrder::Input(..) | PageOrder::Draw(..) | PageOrder::Speakers(_) => {}
            PageOrder::Fact(id, fact) => tell_game(&self.games, id, OfGame::Learned(fact)),
            PageOrder::Answer(id, answer) => {
                tell_game(&self.games, id, OfGame::Answered(answer));
            }
            PageOrder::Admission(id, admission) => {
                tell_game(&self.games, id, OfGame::Admitted(admission));
            }
            PageOrder::Close(id) => {
                // The game ends with its last sender.
                self.games.lock().remove(&id);
                bridge::order(&Question::ClosePage { page: id.0 });
            }
        }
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
        let seen = Rc::clone(&self.seen);
        rsx! {
            Shown { key: "{page:?}", seen, page }
        }
    }

    fn needs_input(&self) -> bool {
        false
    }

    fn has_every_codec(&self) -> bool {
        true
    }

    fn written(&self) -> Option<String> {
        None
    }

    fn hold_mouse(&self, _hold: Option<Hold>) {}

    fn keep_focus(&self, page: PageId, is_wanted: bool) {
        bridge::order(&Question::FocusPage {
            page: page.0,
            has_focus: is_wanted,
        });
    }

    fn present(&self, wanted: Presentation) {
        bridge::order(&Question::Present {
            is_immersive: wanted.is_immersive,
            orientation: match wanted.orientation {
                Orientation::Any => "any",
                Orientation::Landscape => "landscape",
                Orientation::Portrait => "portrait",
            },
            keep_awake: wanted.keep_awake,
        });
        if self.say.try_send(PagesNews::Presented(wanted)).is_err() {
            tracing::error!("the app hears nothing of pages");
        }
    }
}

#[derive(Props, Clone)]
struct ShownProps {
    seen: Rc<RefCell<HashMap<PageId, Seen>>>,
    page: PageId,
}

impl PartialEq for ShownProps {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.seen, &other.seen) && self.page == other.page
    }
}

/// Where a page is seen.
#[expect(non_snake_case, reason = "a component")]
fn Shown(props: ShownProps) -> Element {
    let ShownProps { seen, page } = props;
    let mut own = use_hook(|| CopyValue::new(None::<Rc<MountedData>>));
    let shown = Rc::clone(&seen);
    use_drop(move || {
        let own = own.take();
        let mut shown = shown.borrow_mut();
        // Another part of the app may show it by now.
        let is_here = shown
            .get(&page)
            .zip(own)
            .is_some_and(|(seen, own)| Rc::ptr_eq(&seen.element, &own));
        if is_here {
            shown.remove(&page);
            bridge::order(&Question::PlacePage {
                page: page.0,
                place: None,
            });
        }
    });
    rsx! {
        div {
            style: "width:100%;height:100%",
            onmounted: move |event| {
                let element = event.data();
                own.set(Some(Rc::clone(&element)));
                let place = None;
                seen.borrow_mut().insert(page, Seen { element, place });
            },
            Hole {}
        }
    }
}
