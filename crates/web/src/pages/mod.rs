//! Games and players of other sites, which the browser shows itself: each in an `iframe`.
//!
//! A player is in the part of the page that shows it. A game lies above the page and follows
//! its place, because a frame that is moved starts over. What decides about a game is the same
//! as in the app, in a worker of its own ([`worker`]).

mod game;
mod parcel;
mod worker;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use dioxus::prelude::*;
use veyvox_pages::{
    engine::{Input, PageId, PageNews, PageOrder, PageSource, Presentation},
    fence::Fence,
    frame::attributes,
};
use veyvox_ui::{Hold, Pages, PagesNews, Wait};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{Element as Place, HtmlIFrameElement};

use self::game::{Match, Screen};
pub(crate) use self::worker::begin as work;
use crate::queue::Queue;

type News = Rc<Queue<PagesNews>>;

/// Everything that is there of a page.
enum Open {
    Player(HtmlIFrameElement),
    Game(Rc<Match>),
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Self::Player(frame) = self {
            frame.remove();
        }
    }
}

/// Every page that is open.
#[derive(Clone, Default)]
pub(crate) struct Frames {
    open: Rc<RefCell<HashMap<PageId, Open>>>,
    news: News,
    speakers: Rc<RefCell<Option<String>>>,
    screen: Rc<Screen>,
}

impl PartialEq for Frames {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.open, &other.open)
    }
}

impl Frames {
    fn open(&self, id: PageId, source: PageSource) -> Result<Open, JsValue> {
        let fence = Fence::around(&source).ok_or("a page that is never shown")?;
        let document = web_sys::window().and_then(|window| window.document());
        let document = document.ok_or("there is no page")?;
        let frame: HtmlIFrameElement = document.create_element("iframe")?.unchecked_into();
        frame.set_attribute("style", "display:block;width:100%;height:100%;border:0")?;
        let attributes = attributes(&source, &fence, true);
        match source {
            PageSource::Player(_) => {
                for (name, value) in attributes {
                    frame.set_attribute(name, &value)?;
                }
                Ok(Open::Player(frame))
            }
            PageSource::Game(page) => {
                let assets = fence.assets().unwrap_or_default();
                let speakers = Rc::clone(&self.speakers);
                let game = Match::begin(id, &page, assets, Rc::clone(&self.news), speakers)?;
                game.load(frame, attributes);
                Ok(Open::Game(game))
            }
        }
    }

    fn game(&self, id: PageId) -> Option<Rc<Match>> {
        match self.open.borrow().get(&id)? {
            Open::Game(game) => Some(Rc::clone(game)),
            Open::Player(_) => None,
        }
    }

    /// Shows a page there.
    fn hang(&self, id: PageId, place: &Place) {
        if let Some(Open::Player(frame)) = self.open.borrow().get(&id) {
            let _ = place.append_child(frame);
        }
        if let Some(game) = self.game(id) {
            game.show(place);
        }
    }

    fn take_down(&self, id: PageId, place: &Place) {
        if let Some(game) = self.game(id) {
            game.hide(place);
        }
    }
}

impl Pages for Frames {
    fn order(&self, order: PageOrder) {
        match order {
            PageOrder::Open(id, source) => match self.open(id, source) {
                Ok(open) => {
                    self.open.borrow_mut().insert(id, open);
                }
                Err(error) => {
                    tracing::error!(?error, "a page is not shown");
                    self.news.tell(PagesNews::Said(PageNews::Failed(id)));
                }
            },
            PageOrder::Input(id, Input::Focus(true)) => {
                if let Some(game) = self.game(id) {
                    game.focus();
                }
            }
            // The browser hears and draws everything itself.
            PageOrder::Input(..) | PageOrder::Draw(..) => {}
            PageOrder::Fact(id, _) | PageOrder::Answer(id, _) | PageOrder::Admission(id, _) => {
                if let Some(game) = self.game(id) {
                    game.tell(&order);
                }
            }
            PageOrder::Close(id) => {
                let open = self.open.borrow_mut().remove(&id);
                if let Some(Open::Game(game)) = &open {
                    game.end();
                }
            }
            PageOrder::Speakers(device) => {
                self.speakers.replace(device);
                for open in self.open.borrow().values() {
                    if let Open::Game(game) = open {
                        game.follow_speakers();
                    }
                }
            }
        }
    }

    fn next(&self) -> Wait<PagesNews> {
        let news = Rc::clone(&self.news);
        Box::pin(async move { news.next().await })
    }

    fn view(&self, page: PageId) -> Element {
        let frames = self.clone();
        rsx! {
            Shown { key: "{page:?}", frames, page }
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
        if let Some(game) = self.game(page) {
            game.keep_focus(is_wanted);
        }
    }

    fn present(&self, wanted: Presentation) {
        self.screen.present(wanted, &self.news);
    }
}

#[derive(Props, Clone, PartialEq)]
struct ShownProps {
    frames: Frames,
    page: PageId,
}

/// Where a page is shown.
#[expect(non_snake_case, reason = "a component")]
fn Shown(props: ShownProps) -> Element {
    let ShownProps { frames, page } = props;
    let mut place = use_hook(|| CopyValue::new(None::<Place>));
    let own = frames.clone();
    use_drop(move || {
        if let Some(place) = place.take() {
            own.take_down(page, &place);
        }
    });
    rsx! {
        div {
            style: "width:100%;height:100%",
            onmounted: move |event| {
                if let Some(element) = event.downcast::<Place>() {
                    frames.hang(page, element);
                    place.set(Some(element.clone()));
                }
            },
        }
    }
}
