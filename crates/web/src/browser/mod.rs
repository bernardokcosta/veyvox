//! Everything that the user interface asks of where it runs.

mod clipboard;
mod field;
mod files;
mod history;
mod keyboard;
mod lighter;
mod listener;
mod lists;
mod machine;
mod news;
mod notices;
mod old_app;
mod pictures;
mod renewal;
mod sounds;
pub(crate) mod storage;
mod texts;
mod touch;
mod workers;

use std::{any::Any, rc::Rc, time::Duration};

use dioxus::prelude::{DragData, MountedData};
use reqwest::Client;
use tokio::sync::watch;
use veyvox_client::{
    Origin, Token,
    files::{Outbound, Place},
    link::http_client,
};
use veyvox_locale::{Catalog, Language};
use veyvox_ui::{
    Area, Autostart, Call, Detector, Field, GlobalKeys, Host, KeyPress, Keybind, Machine, Notice,
    Notices, Percent, Prepared, Push, ScreenKeyboard, Shown, Tastes, UpdateState, UpdateWay, Wait,
    Wanted, Which, WindowShape, WindowState,
};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Document, Element, Event, HtmlElement, Location, MediaQueryList, MouseEvent, Window,
};

use self::{
    history::History, news::News, notices::Notifier, old_app::OldApp, sounds::Sounds,
    storage::Storage, texts::Texts, touch::Finger,
};
pub(crate) use self::{listener::Listener, texts::asset};

/// The bar of a phone's browser has the colour of the page.
const COLORS: [&str; 2] = ["#0b0b10", "#d4d4e2"];

/// This browser, for the user interface.
pub(crate) struct Browser {
    window: Window,
    document: Document,
    /// The server that this page came from, and the only one it talks to.
    server: Origin,
    http: Client,
    storage: Storage,
    news: Rc<News>,
    notifier: Notifier,
    sounds: Sounds,
    texts: Texts,
    is_light: MediaQueryList,
    less_motion: MediaQueryList,
    less_glass: MediaQueryList,
    state: watch::Sender<WindowState>,
    old_app: Option<OldApp>,
    updates: watch::Sender<UpdateState>,
    keys: watch::Sender<GlobalKeys>,
    history: Rc<History>,
    keyboard: watch::Sender<ScreenKeyboard>,
    finger: Finger,
}

impl Browser {
    /// The one that shows this page.
    pub(crate) fn here() -> Result<Self, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let document = window.document().ok_or(JsValue::NULL)?;
        let address = window.location().origin()?;
        let server: Origin = address.parse().map_err(|_| JsValue::from(address))?;
        let prefers = |what: &str| window.match_media(what)?.ok_or(JsValue::NULL);
        let is_light = prefers("(prefers-color-scheme: light)")?;
        let less_motion = prefers("(prefers-reduced-motion: reduce)")?;
        // Where a browser does not know the question, the answer is no.
        let less_glass = prefers("(prefers-reduced-transparency: reduce)")?;
        let http = http_client().map_err(|error| JsValue::from(error.to_string()))?;
        let state = watch::Sender::new(state_of(&document));
        let news = Rc::<News>::default();
        Ok(Self {
            storage: Storage::of(&window),
            notifier: Notifier::new(window.clone(), Rc::clone(&news)),
            news,
            sounds: Sounds::default(),
            texts: Texts::default(),
            old_app: OldApp::of(&window, &document),
            updates: watch::Sender::new(UpdateState::Unknown),
            keys: watch::Sender::new(GlobalKeys::OnlyHere),
            history: History::of(&window)?,
            keyboard: watch::Sender::new(ScreenKeyboard::default()),
            finger: Finger::of(&window)?,
            window,
            document,
            server,
            http,
            is_light,
            less_motion,
            less_glass,
            state,
        })
    }

    /// Takes over what the page before this one kept, listens to what happens, and loads the
    /// texts. `calls` says whether somebody is in a call here.
    pub(crate) async fn begin(&self, calls: watch::Receiver<bool>) {
        self.storage.adopt(&self.server);
        if let Err(error) = self.listen() {
            tracing::error!(?error, "not everything that happens is heard");
        }
        renewal::follow(self.window.clone(), calls);
        if let Some(app) = &self.old_app {
            app.follow(self.version(), &self.updates);
        }
        self.texts.begin(&self.window, self).await;
    }

    fn listen(&self) -> Result<(), JsValue> {
        self.notifier.listen()?;
        for look in [&self.is_light, &self.less_motion, &self.less_glass] {
            let news = Rc::clone(&self.news);
            Listener::new(look, "change", move |_: Event| news.tell(Call::Looks))?.forever();
        }

        let news = Rc::clone(&self.news);
        Listener::new(&self.window, "online", move |_: Event| {
            news.tell(Call::Check {
                network_changed: true,
            });
        })?
        .forever();

        self.history.listen(&self.window, &self.news)?;
        self.finger.listen(&self.news)?;
        keyboard::listen(&self.window, &self.document, &self.keyboard)?;
        touch::hold(&self.window, &self.document)?;
        touch::drag(&self.window, &self.document)?;

        for (target, event) in [
            (self.document.unchecked_ref(), "visibilitychange"),
            (self.window.unchecked_ref::<web_sys::EventTarget>(), "focus"),
            (self.window.unchecked_ref(), "blur"),
        ] {
            let (document, state) = (self.document.clone(), self.state.clone());
            let news = Rc::clone(&self.news);
            Listener::new(target, event, move |_: Event| {
                let now = state_of(&document);
                let before = state.send_replace(now);
                if now.is_visible && !before.is_visible {
                    // The browser may have held everything back while nobody looked.
                    news.tell(Call::Check {
                        network_changed: false,
                    });
                }
            })?
            .forever();
        }

        // A link never leads away from the page: that would end a call.
        let window = self.window.clone();
        Listener::new(&self.document, "click", move |event: MouseEvent| {
            let target = event.target().and_then(|it| it.dyn_into::<Element>().ok());
            let link = target.and_then(|it| it.closest("a[href]").ok().flatten());
            if let Some(address) = link.and_then(|link| link.get_attribute("href"))
                && !event.default_prevented()
            {
                event.prevent_default();
                open(&window, &address);
            }
        })?
        .forever();
        Ok(())
    }

    fn root(&self) -> Option<HtmlElement> {
        self.document.document_element()?.dyn_into().ok()
    }

    fn set_meta(&self, name: &str, content: &str) {
        let tag = self
            .document
            .query_selector(&format!("meta[name=\"{name}\"]"));
        if let Ok(Some(tag)) = tag {
            let _ = tag.set_attribute("content", content);
        }
    }
}

/// What an address says below the server.
fn path(location: &Location) -> String {
    let parts = [location.pathname(), location.search(), location.hash()];
    parts.into_iter().filter_map(Result::ok).collect()
}

fn state_of(document: &Document) -> WindowState {
    WindowState {
        is_visible: !document.hidden(),
        is_in_front: document.has_focus().unwrap_or(false),
        shape: WindowShape::Free,
    }
}

/// Shows a page elsewhere. Nothing but pages and mail is ever opened: a message must not be
/// able to run a script.
fn open(window: &Window, address: &str) {
    let is_page = ["https://", "http://", "mailto:"]
        .iter()
        .any(|start| address.starts_with(start));
    if is_page {
        let _ =
            window.open_with_url_and_target_and_features(address, "_blank", "noopener,noreferrer");
    }
}

/// The element behind a part of the interface.
fn element(part: &MountedData) -> Option<Element> {
    part.downcast::<Element>().cloned()
}

impl Host for Browser {
    fn http(&self) -> Client {
        self.http.clone()
    }

    fn outside_http(&self) -> Client {
        // A browser itself sends nothing of the session to anybody else.
        self.http.clone()
    }

    fn only_server(&self) -> Option<Origin> {
        Some(self.server.clone())
    }

    fn address(&self) -> Option<String> {
        Some(path(&self.window.location()))
    }

    fn show_address(&self, path: &str, is_step: bool) {
        self.history.show(path, is_step);
    }

    fn is_touched(&self) -> bool {
        self.finger.is_main()
    }

    fn screen(&self) -> Option<(f64, f64)> {
        let screen = self.window.screen().ok()?;
        Some((screen.width().ok()?.into(), screen.height().ok()?.into()))
    }

    fn screen_keyboard(&self) -> Option<watch::Receiver<ScreenKeyboard>> {
        Some(self.keyboard.subscribe())
    }

    fn set_depth(&self, depth: usize) {
        self.history.set_depth(depth);
    }

    fn languages(&self) -> Vec<String> {
        let languages = self.window.navigator().languages();
        languages.iter().filter_map(|it| it.as_string()).collect()
    }

    fn is_light(&self) -> bool {
        self.is_light.matches()
    }

    fn tastes(&self) -> Tastes {
        Tastes {
            less_motion: self.less_motion.matches(),
            less_glass: self.less_glass.matches(),
        }
    }

    fn is_mac(&self) -> bool {
        let agent = self.window.navigator().user_agent().unwrap_or_default();
        ["Macintosh", "iPhone", "iPad"]
            .iter()
            .any(|name| agent.contains(name))
    }

    fn load(&self, name: &str) -> Option<String> {
        self.storage.read(name)
    }

    fn save(&self, name: &str, text: String) {
        self.storage.write(name, &text);
    }

    fn token(&self, _server: &Origin) -> Wait<Option<Token>> {
        let token = self.storage.token();
        Box::pin(async move { token })
    }

    fn keep_token(&self, _server: &Origin, token: Option<Token>) {
        self.storage.keep_token(token.as_ref());
    }

    fn open_link(&self, address: &str) {
        open(&self.window, address);
    }

    fn copy(&self, text: String) {
        clipboard::copy(&self.document, text);
    }

    fn copy_picture(&self, address: &str) -> Wait<bool> {
        Box::pin(clipboard::copy_picture(address.to_owned()))
    }

    fn choose_files(&self) -> Wait<Vec<Outbound>> {
        Box::pin(files::choose(self.document.clone(), "", true))
    }

    fn choose_file(&self, wanted: Wanted) -> Wait<Option<Outbound>> {
        let kinds = match wanted {
            Wanted::Picture => "image/*",
            Wanted::Sound => "audio/*",
        };
        let files = files::choose(self.document.clone(), kinds, false);
        Box::pin(async move { files.await.into_iter().next() })
    }

    fn read(&self, file: &Outbound) -> Wait<Option<Vec<u8>>> {
        Box::pin(files::read(file.clone()))
    }

    fn open_sound(&self, file: &Outbound) -> Wait<Option<Rc<[f32]>>> {
        Box::pin(sounds::samples(file.clone()))
    }

    fn kept_sound(&self, name: &str) -> Wait<Option<String>> {
        let sound = self.sounds.kept(name);
        Box::pin(async move { sound })
    }

    fn keep_sound(&self, name: &str, file: Vec<u8>) -> Wait<Option<String>> {
        let sound = self.sounds.keep(name, &file);
        Box::pin(async move { sound })
    }

    fn open_picture(&self, file: &Outbound) -> Wait<Option<Shown>> {
        Box::pin(pictures::open(file.clone()))
    }

    fn cut_picture(&self, file: &Outbound, area: Area, most: Option<u32>) -> Wait<Option<Vec<u8>>> {
        Box::pin(pictures::cut(file.clone(), area, most))
    }

    fn choose_place(&self, name: &str) -> Wait<Option<Place>> {
        Box::pin(files::choose_place(self.window.clone(), name.to_owned()))
    }

    fn dropped_files(&self, event: &DragData) -> Vec<Outbound> {
        files::dropped(event)
    }

    fn copied_files(&self) -> Wait<Vec<Outbound>> {
        Box::pin(clipboard::copied(self.document.clone()))
    }

    fn prepare(
        &self,
        file: Outbound,
        may_shrink: bool,
        percent: Percent,
    ) -> Wait<Option<Prepared>> {
        Box::pin(pictures::prepare(file, may_shrink, percent))
    }

    fn forget_file(&self, file: &Outbound) {
        files::forget(file);
    }

    fn selected_text(&self, element: &MountedData) -> Option<String> {
        let row = self::element(element)?;
        let selection = self.window.get_selection().ok()??;
        let text = String::from(selection.to_string());
        let is_here = selection.contains_node_with_allow_partial_containment(&row, true);
        (is_here.unwrap_or(false) && !text.is_empty()).then_some(text)
    }

    /// The browser shows titles itself.
    fn title_under_mouse(&self, _element: &MountedData) -> Option<String> {
        None
    }

    fn field(&self, element: &MountedData) -> Option<Field> {
        field::state(&self.window, &self::element(element)?)
    }

    fn is_writing(&self, _element: &MountedData) -> bool {
        self.document
            .active_element()
            .is_some_and(|element| field::is_one(&element))
    }

    fn write(&self, element: &MountedData, text: &str, caret: usize) {
        if let Some(element) = self::element(element) {
            field::write(&element, text, caret);
        }
    }

    /// They come from where the page came from.
    fn show_pictures_of(&self, _server: &Origin) {}

    fn set_scale(&self, _element: &MountedData, scale: f32, _least_width: f32) -> f64 {
        let Some(root) = self.root() else {
            return 1.0;
        };
        let (style, text) = (root.style(), scale.to_string());
        let _ = style.set_property("zoom", &text);
        let _ = style.set_property("--interface-scale", &text);
        scale.into()
    }

    fn hold_list(&self, list: &MountedData) -> Option<Rc<dyn Any>> {
        let held = lists::hold(&element(list)?);
        held.inspect_err(|error| tracing::warn!(?error, "a list does not hold still"))
            .ok()
    }

    fn pixels(&self, _element: &MountedData) -> f64 {
        self.window.device_pixel_ratio()
    }

    fn set_full_screen(&self, is_full: bool) {
        if is_full {
            // Without somebody having just pressed something it is refused.
            if let Some(root) = self.document.document_element() {
                let _ = root.request_fullscreen();
            }
        } else if self.document.fullscreen_element().is_some() {
            self.document.exit_fullscreen();
        }
    }

    fn set_colors(&self, is_light: bool) {
        let theme = if is_light { "light" } else { "dark" };
        if let Some(root) = self.root() {
            let _ = root.dataset().set("theme", theme);
        }
        self.set_meta("color-scheme", theme);
        self.set_meta("theme-color", COLORS[usize::from(is_light)]);
    }

    fn has_attention(&self) -> bool {
        let state = state_of(&self.document);
        state.is_visible && state.is_in_front
    }

    fn show_waiting(&self, count: u32) {
        news::show_waiting(&self.window.navigator(), count);
    }

    fn set_language(&self, language: Language) {
        if let Some(root) = self.document.document_element() {
            let _ = root.set_attribute("lang", language.code());
        }
        // For whoever installs the page as an app.
        if let Ok(Some(link)) = self.document.query_selector("link[rel=\"manifest\"]") {
            let address = format!("/manifest-{}.webmanifest", language.code());
            let _ = link.set_attribute("href", &address);
        }
    }

    fn first_catalog(&self) -> Catalog {
        self.texts.first()
    }

    fn catalog(&self, language: Language) -> Wait<Option<Catalog>> {
        let (window, english) = (self.window.clone(), self.texts.english());
        Box::pin(async move { texts::read(&window, language, english).await })
    }

    fn detector(&self) -> Option<Rc<dyn Detector>> {
        None
    }

    fn next_call(&self) -> Wait<Call> {
        let news = Rc::clone(&self.news);
        Box::pin(async move { news.next().await })
    }

    fn notices(&self) -> Notices {
        self.notifier.state()
    }

    fn ask_for_notices(&self) -> Wait<Notices> {
        self.notifier.ask()
    }

    fn notify(&self, notice: Notice) {
        self.notifier.show(&notice);
    }

    fn withdraw(&self, which: Which) {
        self.notifier.withdraw(which);
    }

    fn push(&self) -> Option<Rc<dyn Push>> {
        self.notifier.push()
    }

    fn machine(&self) -> Wait<Option<Machine>> {
        let navigator = self.window.navigator();
        Box::pin(async move { Some(machine::read(&navigator).await.machine()) })
    }

    fn autostart(&self) -> Wait<Option<Autostart>> {
        Box::pin(async { None })
    }

    fn set_autostart(&self, _autostart: Autostart) -> Wait<Option<Autostart>> {
        Box::pin(async { None })
    }

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    fn update_way(&self) -> Option<UpdateWay> {
        self.old_app.as_ref().map(OldApp::way)
    }

    fn updates(&self) -> watch::Receiver<UpdateState> {
        self.updates.subscribe()
    }

    fn update_trouble(&self) -> Option<String> {
        None
    }

    fn check_for_update(&self) {
        if let Some(app) = &self.old_app {
            app.check();
        }
    }

    fn install_update(&self) {
        let is_ready = matches!(*self.updates.borrow(), UpdateState::Ready { .. });
        if let Some(app) = self.old_app.as_ref().filter(|_| is_ready) {
            app.install();
            return;
        }
        let window = self.window.clone();
        begin(async move { renewal::renew(&window).await });
    }

    fn window(&self) -> watch::Receiver<WindowState> {
        self.state.subscribe()
    }

    /// A page hears keys only while it is in front.
    fn global_keys(&self) -> watch::Receiver<GlobalKeys> {
        self.keys.subscribe()
    }

    fn follow_keys(&self, _keys: &[Keybind]) {}

    fn next_key(&self) -> Wait<KeyPress> {
        Box::pin(std::future::pending())
    }

    fn allow_keys(&self) {}
}

/// Waits for something that the browser does.
pub(crate) async fn done(promise: web_sys::js_sys::Promise) -> Result<JsValue, JsValue> {
    wasm_bindgen_futures::JsFuture::from(promise).await
}

/// Begins something that nobody waits for.
fn begin(work: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(work);
}

/// As long as something that comes right after may take.
const SOON: Duration = Duration::from_millis(200);
