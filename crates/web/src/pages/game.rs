//! The end of a game that is in the page: its frame, and what stands between that and the
//! worker with its rules.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    time::Duration,
};

use serde::Serialize;
use veyvox_client::time::sleep;
use veyvox_pages::engine::{GamePage, PageId, PageNews, PageOrder, Presentation, Wish};
use veyvox_ui::PagesNews;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Element, Event, HtmlElement, HtmlIFrameElement, HtmlScriptElement, MessageEvent,
    Worker, WorkerOptions, WorkerType,
    js_sys::{Array, Function, JSON, Object, Promise, Reflect, global},
};

use super::{
    News,
    parcel::{About, Parcel, bytes_of},
};
use crate::browser::{Listener, asset, done};

/// What `games.js` is called in the page.
const SCRIPTS: &str = "veyvoxGames";
/// How soon a held key is let go after the game loses the keyboard without the page noticing.
const KEYS: Duration = Duration::from_millis(200);
/// Above the call, and below everything that opens over it.
const SHOWN: &str = "position:fixed;z-index:15";
/// It goes on without being seen: a frame that is not displayed at all stands still.
const HIDDEN: &str = "position:fixed;left:0;top:0;width:0;height:0;opacity:0;\
    pointer-events:none;z-index:-1";
/// While it is there, nothing over the game blurs what the game draws, see `globals.css`.
const MARK: &str = "data-game-on-screen";

/// The scripts that a game needs beside it, loaded with the first one.
async fn scripts() -> Result<JsValue, JsValue> {
    thread_local! {
        static LOADED: RefCell<Option<Promise>> = const { RefCell::new(None) };
    }
    let loaded = LOADED.with_borrow(Clone::clone);
    let loaded = loaded.unwrap_or_else(|| {
        let loaded = Promise::new(&mut |done, fail| {
            if let Err(error) = load(&done, &fail) {
                let _ = fail.call1(&JsValue::NULL, &error);
            }
        });
        LOADED.set(Some(loaded.clone()));
        loaded
    });
    let answer = done(loaded).await;
    if answer.is_err() {
        // The next game tries again.
        LOADED.set(None);
    }
    answer?;
    get(&global(), SCRIPTS)
}

fn load(done: &Function, fail: &Function) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let document = window.document().ok_or(JsValue::NULL)?;
    let script: HtmlScriptElement = document.create_element("script")?.unchecked_into();
    script.set_type("module");
    script.set_onload(Some(done));
    script.set_onerror(Some(fail));
    script.set_src(&asset(&window, "games.js"));
    document
        .head()
        .ok_or(JsValue::NULL)?
        .append_child(&script)?;
    Ok(())
}

fn get(from: &JsValue, name: &str) -> Result<JsValue, JsValue> {
    Reflect::get(from, &name.into())
}

/// Something made of a class in `games.js`.
struct Made(JsValue);

impl Made {
    fn new(scripts: &JsValue, class: &str, words: &Array) -> Result<Self, JsValue> {
        let class: Function = get(scripts, class)?.dyn_into()?;
        Reflect::construct(&class, words).map(Self)
    }

    fn call(&self, name: &str, words: &Array) -> JsValue {
        let done = get(&self.0, name)
            .and_then(JsCast::dyn_into::<Function>)
            .and_then(|function| function.apply(&self.0, words));
        done.unwrap_or_else(|error| {
            tracing::error!(name, ?error, "a script for games");
            JsValue::UNDEFINED
        })
    }
}

/// A value as JSON makes it.
fn plain(value: &impl Serialize) -> JsValue {
    let json = serde_json::to_string(value).unwrap_or_default();
    JSON::parse(&json).unwrap_or(JsValue::NULL)
}

/// The frame of a game, and what makes something of it.
struct Shown {
    frame: HtmlIFrameElement,
    /// What the frame is in, for as long as it is there.
    host: HtmlElement,
    /// Where the scripts hear what the rules say.
    engine: Object,
    bridge: Made,
    keeper: Made,
    scripts: JsValue,
    _say: Closure<dyn FnMut(String, String, JsValue)>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.keeper.call("close", &Array::new());
        self.bridge.call("close", &Array::new());
        self.host.remove();
    }
}

/// The worker with the rules of a game.
struct Rules {
    worker: Worker,
    /// What it is told once it listens. `None` since then.
    waiting: RefCell<Option<Vec<Parcel>>>,
}

impl Rules {
    fn tell(&self, parcel: Parcel) {
        if let Some(waiting) = &mut *self.waiting.borrow_mut() {
            waiting.push(parcel);
            return;
        }
        let (parts, transferred) = parcel.write();
        let told = self.worker.post_message_with_transfer(&parts, &transferred);
        if let Err(error) = told {
            tracing::warn!(?error, "a game hears nothing");
        }
    }

    fn is_ready(&self) {
        let waiting = self.waiting.take();
        for parcel in waiting.unwrap_or_default() {
            self.tell(parcel);
        }
    }
}

/// A game that is open.
pub(super) struct Match {
    id: PageId,
    news: News,
    rules: Rc<Rules>,
    assets: String,
    speakers: Rc<RefCell<Option<String>>>,
    shown: RefCell<Option<Shown>>,
    /// Where it is shown, and what keeps it there.
    place: RefCell<Option<Element>>,
    follower: RefCell<Option<Made>>,
    /// Whether the game should have the keyboard as long as nobody writes.
    keeps_focus: Cell<bool>,
    /// The keys that went down in the game and not up yet.
    held: RefCell<BTreeSet<String>>,
    is_over: Cell<bool>,
    listeners: RefCell<Option<(Listener<MessageEvent>, Listener<Event>)>>,
}

impl Match {
    /// Begins one. It is not seen before [`Self::load`].
    pub(super) fn begin(
        id: PageId,
        page: &GamePage,
        assets: String,
        news: News,
        speakers: Rc<RefCell<Option<String>>>,
    ) -> Result<Rc<Self>, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let options = WorkerOptions::new();
        options.set_type(WorkerType::Module);
        // The same program as this page, compiled already.
        let worker = Worker::new_with_options(&asset(&window, "page.js"), &options)?;
        worker.post_message(&wasm_bindgen::module())?;
        let page = serde_json::to_string(page).map_err(|error| error.to_string())?;
        let rules = Rc::new(Rules {
            worker,
            waiting: RefCell::new(Some(vec![Parcel::new(About::Start, page)])),
        });
        let game = Rc::new(Self {
            id,
            news,
            rules,
            assets,
            speakers,
            shown: RefCell::default(),
            place: RefCell::default(),
            follower: RefCell::default(),
            keeps_focus: Cell::default(),
            held: RefCell::default(),
            is_over: Cell::default(),
            listeners: RefCell::default(),
        });
        let own = Rc::downgrade(&game);
        let heard = Listener::new(&game.rules.worker, "message", move |event: MessageEvent| {
            if let (Some(game), Some(parcel)) = (own.upgrade(), Parcel::read(&event.data())) {
                game.hear(parcel);
            }
        })?;
        let own = Rc::downgrade(&game);
        let failed = Listener::new(&game.rules.worker, "error", move |_: Event| {
            if let Some(game) = own.upgrade() {
                game.fail(&"the worker broke".into());
            }
        })?;
        game.listeners.replace(Some((heard, failed)));
        Ok(game)
    }

    fn fail(&self, error: &JsValue) {
        if !self.is_over.get() {
            tracing::error!(?error, "a game is not shown");
            self.news.tell(PagesNews::Said(PageNews::Failed(self.id)));
        }
    }

    /// Loads its page into the frame, once somebody listens to it.
    pub(super) fn load(
        self: &Rc<Self>,
        frame: HtmlIFrameElement,
        attributes: Vec<(&'static str, String)>,
    ) {
        let game = Rc::clone(self);
        spawn_local(async move {
            let loaded = match scripts().await {
                _ if game.is_over.get() => return,
                Ok(scripts) => game.make(scripts, &frame, attributes),
                Err(error) => Err(error),
            };
            if let Err(error) = loaded {
                game.fail(&error);
            }
        });
    }

    fn make(
        &self,
        scripts: JsValue,
        frame: &HtmlIFrameElement,
        attributes: Vec<(&'static str, String)>,
    ) -> Result<(), JsValue> {
        let host: HtmlElement = document()?.create_element("div")?.unchecked_into();
        host.set_class_name("overflow-hidden bg-surface-base");
        host.append_child(frame)?;

        let rules = Rc::clone(&self.rules);
        let say = Closure::<dyn FnMut(String, String, JsValue)>::new(
            move |speaker: String, json: String, bytes: JsValue| {
                if let Some(about @ (About::Game | About::Page)) = About::read(&speaker) {
                    let bytes = bytes_of(&bytes);
                    rules.tell(Parcel {
                        bytes,
                        ..Parcel::new(about, json)
                    });
                }
            },
        );
        let engine = Object::new();
        Reflect::set(&engine, &"say".into(), say.as_ref())?;
        let words = Array::of3(&engine, frame, &self.assets.clone().into());
        let shown = Shown {
            bridge: Made::new(&scripts, "Bridge", &words)?,
            keeper: Made::new(&scripts, "Keeper", &Array::of1(frame))?,
            frame: frame.clone(),
            host: host.clone(),
            engine,
            scripts,
            _say: say,
        };
        self.shown.replace(Some(shown));
        self.follow_speakers();
        self.arrange();

        // Now somebody hears what the first script of the game says.
        for (name, value) in attributes {
            frame.set_attribute(name, &value)?;
        }
        // Beside everything of the interface, or it would be above all of it.
        let root = document()?.get_element_by_id("root");
        root.ok_or("there is no page")?.append_child(&host)?;
        self.keep_focus(self.keeps_focus.get());
        Ok(())
    }

    fn hear(self: &Rc<Self>, parcel: Parcel) {
        match parcel.about {
            About::Ready => self.rules.is_ready(),
            About::ToPage => {
                if let Some(shown) = &*self.shown.borrow() {
                    let bytes = parcel.bytes.is_some();
                    let (parts, _) = parcel.write();
                    let transferred = Array::new();
                    if !parts.get(3).is_null() {
                        transferred.push(&parts.get(3));
                    }
                    let bytes = if bytes { parts.get(2) } else { JsValue::NULL };
                    let words = Array::of3(&parts.get(1), &bytes, &transferred);
                    let told = get(&shown.engine, "hear")
                        .and_then(JsCast::dyn_into::<Function>)
                        .and_then(|hear| hear.apply(&shown.engine, &words));
                    if let Err(error) = told {
                        tracing::warn!(?error, "a game hears nothing");
                    }
                }
            }
            About::Wish => {
                if let Ok(wish) = serde_json::from_str(&parcel.json) {
                    self.grant(wish);
                }
            }
            _ => {}
        }
    }

    fn wish(&self, wish: Wish) {
        self.news
            .tell(PagesNews::Said(PageNews::Wish(self.id, wish)));
    }

    fn grant(self: &Rc<Self>, wish: Wish) {
        match wish {
            Wish::Ready => {
                self.release_keys();
                self.wish(Wish::Ready);
                self.keeper("focus", &Array::of1(&true.into()));
            }
            Wish::Key(code, true) => {
                if !self.has_keyboard() || !self.held.borrow_mut().insert(code.clone()) {
                    return;
                }
                let is_first = self.held.borrow().len() == 1;
                self.wish(Wish::Key(code, true));
                if is_first {
                    self.watch_keys();
                }
            }
            Wish::Key(code, false) => {
                if self.held.borrow_mut().remove(&code) {
                    self.wish(Wish::Key(code, false));
                }
            }
            wish => self.wish(wish),
        }
    }

    fn keeper(&self, name: &str, words: &Array) -> JsValue {
        let shown = self.shown.borrow();
        shown
            .as_ref()
            .map_or(JsValue::UNDEFINED, |it| it.keeper.call(name, words))
    }

    fn has_keyboard(&self) -> bool {
        self.keeper("hasKeyboard", &Array::new()).is_truthy()
    }

    /// The frame can lose the keyboard to another part of the page without any event here, and
    /// then nobody hears what is let go.
    fn watch_keys(self: &Rc<Self>) {
        let game = Rc::clone(self);
        spawn_local(async move {
            loop {
                sleep(KEYS).await;
                if game.held.borrow().is_empty() {
                    return;
                }
                if !game.has_keyboard() {
                    game.release_keys();
                    return;
                }
            }
        });
    }

    fn release_keys(&self) {
        for code in self.held.take() {
            self.wish(Wish::Key(code, false));
        }
    }

    // --- What the app says ---

    pub(super) fn tell(&self, order: &PageOrder) {
        if let Ok(order) = serde_json::to_string(order) {
            self.rules.tell(Parcel::new(About::Order, order));
        }
    }

    pub(super) fn focus(&self) {
        self.keeper("focus", &Array::of1(&false.into()));
    }

    pub(super) fn keep_focus(&self, is_wanted: bool) {
        self.keeps_focus.set(is_wanted);
        self.keeper("want", &Array::of1(&is_wanted.into()));
    }

    pub(super) fn follow_speakers(&self) {
        if let Some(shown) = &*self.shown.borrow() {
            let device = self.speakers.borrow().clone();
            let device = device.map_or(JsValue::NULL, JsValue::from);
            shown.bridge.call("setSpeakers", &Array::of1(&device));
        }
    }

    pub(super) fn show(&self, place: &Element) {
        self.place.replace(Some(place.clone()));
        self.arrange();
    }

    /// Hides it, unless it is somewhere else by now.
    pub(super) fn hide(&self, place: &Element) {
        let is_there = self.place.borrow().as_ref() == Some(place);
        if is_there {
            self.place.take();
            self.arrange();
        }
    }

    /// Puts the frame where the game is shown, or away.
    fn arrange(&self) {
        if let Some(follower) = self.follower.take() {
            follower.call("close", &Array::new());
        }
        let shown = self.shown.borrow();
        let Some(shown) = &*shown else {
            return;
        };
        let place = self.place.borrow().clone();
        mark(place.is_some());
        let style = if place.is_some() { SHOWN } else { HIDDEN };
        let _ = shown.host.set_attribute("style", style);
        let hidden = if place.is_some() { "false" } else { "true" };
        let _ = shown.host.set_attribute("aria-hidden", hidden);
        match place {
            Some(place) => {
                let words = Array::of2(&place, &shown.host);
                match Made::new(&shown.scripts, "Follower", &words) {
                    Ok(follower) => {
                        self.follower.replace(Some(follower));
                    }
                    Err(error) => tracing::error!(?error, "a game does not know its place"),
                }
            }
            // It must not go on hearing what somebody writes.
            None => {
                let _ = shown.frame.blur();
            }
        }
    }

    pub(super) fn end(&self) {
        self.is_over.set(true);
        self.release_keys();
        self.place.take();
        self.arrange();
        self.shown.take();
        self.listeners.take();
        // It says goodbye to the server, and ends by itself. One that does not listen yet has
        // nobody to say goodbye to.
        if self.rules.waiting.borrow().is_some() {
            self.rules.worker.terminate();
        } else {
            self.rules.tell(Parcel::new(About::End, String::new()));
        }
    }
}

fn document() -> Result<Document, JsValue> {
    let document = web_sys::window().and_then(|window| window.document());
    document.ok_or_else(|| "there is no page".into())
}

fn mark(is_shown: bool) {
    let root = document().ok().and_then(|it| it.document_element());
    if let Some(root) = root {
        let _ = if is_shown {
            root.set_attribute(MARK, "")
        } else {
            root.remove_attribute(MARK)
        };
    }
}

/// Hears from a script what became of a wish.
type Heard = Closure<dyn FnMut(JsValue)>;

/// What a game may do with the screen.
#[derive(Default)]
pub(super) struct Screen {
    presenter: RefCell<Option<Made>>,
    heard: RefCell<Option<Heard>>,
    wanted: Cell<Presentation>,
}

impl Screen {
    pub(super) fn present(self: &Rc<Self>, wanted: Presentation, news: &News) {
        self.wanted.set(wanted);
        if self.presenter.borrow().is_some() {
            self.pass_on();
            return;
        }
        if wanted == Presentation::default() {
            return;
        }
        let (own, news) = (Rc::clone(self), Rc::clone(news));
        spawn_local(async move {
            match scripts().await {
                Ok(scripts) => own.make(&scripts, news),
                Err(error) => tracing::error!(?error, "no scripts for games"),
            }
            own.pass_on();
        });
    }

    fn make(&self, scripts: &JsValue, news: News) {
        if self.presenter.borrow().is_some() {
            return;
        }
        let heard = Closure::<dyn FnMut(JsValue)>::new(move |applied: JsValue| {
            let applied = JSON::stringify(&applied).map(String::from);
            let applied = applied.ok().and_then(|it| serde_json::from_str(&it).ok());
            if let Some(applied) = applied {
                news.tell(PagesNews::Presented(applied));
            }
        });
        match Made::new(scripts, "Presenter", &Array::of1(heard.as_ref())) {
            Ok(presenter) => {
                self.presenter.replace(Some(presenter));
                self.heard.replace(Some(heard));
            }
            Err(error) => tracing::error!(?error, "nobody holds the screen"),
        }
    }

    fn pass_on(&self) {
        if let Some(presenter) = &*self.presenter.borrow() {
            presenter.call("present", &Array::of1(&plain(&self.wanted.get())));
        }
    }
}
