//! The pages that are open. All of this is on the thread of CEF.
//!
//! CEF calls back while it is called, so nothing is held here while it is.

use std::{cell::RefCell, collections::BTreeMap, ffi::c_int, sync::Arc};

use cef::{
    AudioHandler, Browser, BrowserHost, BrowserSettings, CefString, Client, ContextMenuHandler,
    DialogHandler, DisplayHandler, DownloadHandler, Frame, ImplBrowser as _, ImplBrowserHost as _,
    ImplClient, ImplDictionaryValue as _, ImplFrame as _, ImplListValue as _,
    ImplProcessMessage as _, JsdialogHandler, LifeSpanHandler, PaintElementType, PermissionHandler,
    ProcessId, ProcessMessage, RenderHandler, RequestHandler, State, WindowInfo, WrapClient,
    browser_host_create_browser, dictionary_value_create, rc::Rc as _, wrap_client,
};
use tokio::sync::mpsc::{self, error::TrySendError};
use veyvox_game_link::{Told, Wanted, play};
use veyvox_pages::{
    bridge::{Game, ToPage},
    engine::{GamePage, Input, PageCanvas, PageId, PageNews, PageOrder, PageSource},
    fence::Fence,
    own::Own,
};

use crate::{
    end::end,
    guard::{Dialogs, Downloads, Files, Guard, Life, Menus, Permissions, Requests},
    input::Mouse,
    link::{News, Outside, post},
    pace::{Beat, IS_KEPT, Pace},
    renderer::{self, GRAB, HEAR, IS_GAME, RELEASE, SAY},
    screen::{Display, Painter, Screen},
    sound::{Device, Heard, Voice},
    text::read,
};

/// What a page said and its game did not look at yet. Whoever says more than this at once
/// means no harm to anybody but themselves: the rest is left out.
const SAID: usize = 1024;
/// Where [`crate::renderer`] puts the way to the app in our own page.
const ENGINE: &str = "globalThis.veyvox";

/// Everything pages have in common.
struct Desk {
    outside: Outside,
    speakers: Device,
    /// Whether nothing may be heard, for tests.
    is_mute: bool,
    /// Whether pictures can come from the graphics card.
    has_card: bool,
    /// Once a page was shown.
    pace: Option<Pace>,
    open: BTreeMap<PageId, Page>,
}

/// One page.
struct Page {
    guard: Arc<Guard>,
    is_game: bool,
    /// Where its game listens.
    game: Option<mpsc::Sender<Told>>,
    /// Once somebody looked at it for the first time.
    screen: Option<Arc<Screen>>,
    browser: Option<Browser>,
    is_shown: bool,
    mouse: Mouse,
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
}

/// Begins with no pages.
pub(crate) fn begin(outside: Outside, is_mute: bool) {
    let desk = Desk {
        outside,
        speakers: Device::default(),
        is_mute,
        has_card: cfg!(windows),
        pace: None,
        open: BTreeMap::new(),
    };
    DESK.set(Some(desk));
}

fn with_desk<T>(look: impl FnOnce(&mut Desk) -> T) -> Option<T> {
    DESK.with_borrow_mut(|desk| desk.as_mut().map(look))
}

fn with<T>(id: PageId, look: impl FnOnce(&mut Page) -> T) -> Option<T> {
    with_desk(|desk| desk.open.get_mut(&id).map(look)).flatten()
}

fn host(id: PageId) -> Option<BrowserHost> {
    with(id, |page| page.browser.clone())??.host()
}

/// Does what the app says.
pub(crate) fn obey(order: PageOrder) {
    match order {
        PageOrder::Open(id, source) => open(id, source),
        PageOrder::Draw(id, canvas) => draw(id, canvas),
        PageOrder::Input(id, input) => act(id, input),
        PageOrder::Fact(id, fact) => tell_game(id, Told::Learned(fact)),
        PageOrder::Answer(id, answer) => tell_game(id, Told::Answered(answer)),
        PageOrder::Admission(id, admission) => tell_game(id, Told::Admitted(admission)),
        PageOrder::Close(id) => {
            let page = with_desk(|desk| desk.open.remove(&id)).flatten();
            if let Some(host) = page.and_then(|page| page.browser?.host()) {
                host.close_browser(1);
            }
            keep_pace();
        }
        PageOrder::Speakers(device) => {
            with_desk(|desk| desk.speakers.set(device));
        }
    }
}

fn open(id: PageId, source: PageSource) {
    with_desk(|desk| {
        let news = &desk.outside.news;
        let Some(fence) = Fence::around(&source) else {
            tracing::warn!("a page that is never shown");
            news.tell(PageNews::Failed(id));
            return;
        };
        let nonce = format!("{:032x}", rand::random::<u128>());
        let guard = Guard {
            id,
            own: Arc::new(Own::around(&source, &fence, &nonce, ENGINE)),
            fence,
            news: news.clone(),
        };
        let game = match source {
            PageSource::Game(page) => start_game(id, *page, &desk.outside),
            PageSource::Player(_) => None,
        };
        let page = Page {
            guard: Arc::new(guard),
            is_game: game.is_some(),
            game,
            screen: None,
            browser: None,
            is_shown: false,
            mouse: Mouse::default(),
        };
        desk.open.insert(id, page);
    });
}

/// Begins to listen to a game, on threads of its own.
fn start_game(id: PageId, page: GamePage, outside: &Outside) -> Option<mpsc::Sender<Told>> {
    // `Fence` took it already.
    let server = page.server.parse().ok()?;
    let (tell, told) = mpsc::channel(SAID);
    let news = outside.news.clone();
    outside.runtime.spawn(play(
        Game::new(page, false),
        server,
        outside.http.clone(),
        told,
        move |wanted| match wanted {
            Wanted::Page(message) => post(move || tell_page(id, message)),
            Wanted::Wish(wish) => news.tell(PageNews::Wish(id, wish)),
        },
    ));
    Some(tell)
}

fn tell_game(id: PageId, told: Told) {
    let game = with(id, |page| page.game.clone()).flatten();
    if let Some(game) = game
        && let Err(TrySendError::Full(_)) = game.try_send(told)
    {
        tracing::warn!("a game says too much");
    }
}

/// Hands a message to our page around a game.
fn tell_page(id: PageId, message: ToPage) {
    let browser = with(id, |page| page.browser.clone()).flatten();
    if let Some(frame) = browser.and_then(|browser| browser.main_frame()) {
        let (json, bytes) = message.write();
        let mut message = renderer::message(HEAR, &[&json], bytes.as_deref());
        frame.send_process_message(ProcessId::RENDERER, message.as_mut());
    }
}

fn draw(id: PageId, canvas: Option<PageCanvas>) {
    show(id, canvas);
    keep_pace();
}

/// Paints with the screen that somebody looks at pages on. All of them are in one window.
fn keep_pace() {
    if !IS_KEPT {
        return;
    }
    with_desk(|desk| {
        let shown = desk.open.values().find(|page| page.is_shown);
        let canvas = shown
            .and_then(|page| page.screen.as_ref())
            .map(|it| it.canvas());
        if desk.pace.is_none() && canvas.is_some() {
            match Pace::start() {
                Ok(pace) => desk.pace = Some(pace),
                Err(problem) => {
                    // Nothing would ever be seen. The app starts this program again.
                    tracing::error!(%problem, "nobody asks for pictures");
                    end(1);
                }
            }
        }
        if let Some(pace) = &mut desk.pace {
            pace.follow(canvas.map(Beat::of));
        }
    });
}

/// Has every page that is shown paint what is new.
pub(crate) fn ask_for_pictures() {
    let browsers = with_desk(|desk| {
        let shown = desk.open.values().filter(|page| page.is_shown);
        shown
            .filter_map(|page| page.browser.clone())
            .collect::<Vec<_>>()
    });
    for browser in browsers.unwrap_or_default() {
        if let Some(host) = browser.host() {
            host.send_external_begin_frame();
        }
    }
}

fn show(id: PageId, canvas: Option<PageCanvas>) {
    let was_shown = with(id, |page| {
        std::mem::replace(&mut page.is_shown, canvas.is_some())
    });
    let Some(canvas) = canvas else {
        if was_shown == Some(true)
            && let Some(host) = host(id)
        {
            host.was_hidden(1);
        }
        return;
    };
    let Some(screen) = with(id, |page| page.screen.clone()).flatten() else {
        let news = with_desk(|desk| desk.outside.news.clone());
        if let Some(news) = news {
            let screen = Screen::new(id, news, canvas);
            with(id, |page| page.screen = Some(screen));
            create(id);
        }
        return;
    };
    let changes = screen.set_canvas(canvas);
    // Without one it is being made, and asks for all of this when it is there.
    let Some(host) = host(id) else {
        return;
    };
    if was_shown == Some(false) {
        host.was_hidden(0);
    }
    if changes.is_other_size {
        host.notify_screen_info_changed();
        host.was_resized();
    }
    if changes.is_other_rate {
        host.set_windowless_frame_rate(rate(canvas));
    }
    if changes.is_other_way {
        host.invalidate(PaintElementType::VIEW);
    }
}

/// How often Chromium looks for something new.
fn rate(canvas: PageCanvas) -> c_int {
    /// It does not do more.
    const MOST: u32 = 240;
    let rate = if IS_KEPT {
        canvas.rate
    } else {
        // Its own clock does not go with the screen. Twice as often a picture waits half as
        // long for its turn.
        canvas.rate.saturating_mul(2).min(MOST)
    };
    c_int::try_from(rate).unwrap_or(c_int::MAX).max(1)
}

/// Makes the browser of a page that has a screen.
fn create(id: PageId) {
    let Some(Some((guard, screen, is_game, has_card, mut client))) = with_desk(|desk| {
        let page = desk.open.get(&id)?;
        let screen = page.screen.clone()?;
        let sound = Sound {
            device: desk.speakers.clone(),
            handler: Heard::new(desk.speakers.clone(), Voice::default()),
            is_mute: desk.is_mute,
        };
        let handlers = Handlers::new(&page.guard, &screen);
        let news = page.guard.news.clone();
        let client = PageClient::new(id, news, page.game.clone(), sound, handlers);
        Some((
            page.guard.clone(),
            screen,
            page.is_game,
            desk.has_card,
            client,
        ))
    }) else {
        return;
    };
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        shared_texture_enabled: has_card.into(),
        external_begin_frame_enabled: IS_KEPT.into(),
        ..WindowInfo::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: rate(screen.canvas()),
        javascript_dom_paste: State::DISABLED,
        background_color: 0xff00_0000,
        ..BrowserSettings::default()
    };
    let mut info = dictionary_value_create();
    if let Some(info) = &info {
        info.set_bool(Some(&IS_GAME.into()), is_game.into());
    }
    let is_made = browser_host_create_browser(
        Some(&window),
        Some(&mut client),
        Some(&guard.fence.own().into()),
        Some(&settings),
        info.as_mut(),
        // All share the one that is only in memory: what one game loaded need not be loaded
        // again.
        None,
    );
    if is_made == 0 {
        tracing::error!("there is no browser for a page");
        guard.news.tell(PageNews::Failed(id));
    }
}

/// CEF made the browser of a page.
pub(crate) fn created(id: PageId, browser: &Browser) {
    let canvas = with(id, |page| {
        page.browser = Some(browser.clone());
        (page.is_shown, page.screen.as_ref().map(|it| it.canvas()))
    });
    let Some(host) = browser.host() else {
        return;
    };
    match canvas {
        // It was closed before it was there.
        None => host.close_browser(1),
        Some((is_shown, canvas)) => {
            if let Some(canvas) = canvas {
                host.set_windowless_frame_rate(rate(canvas));
            }
            host.was_resized();
            host.was_hidden((!is_shown).into());
        }
    }
}

/// Has a page painted from the start, because what is above it changed. Not at once: CEF is
/// in the middle of something.
pub(crate) fn paint_again(id: PageId) {
    post(move || {
        if let Some(host) = host(id) {
            host.invalidate(PaintElementType::VIEW);
        }
    });
}

/// The graphics card cannot share pictures with us. Everything that is open starts over in
/// memory; that happens with the first picture, so nothing is lost.
#[cfg(windows)]
pub(crate) fn do_without_card() {
    let pages = with_desk(|desk| {
        if !std::mem::replace(&mut desk.has_card, false) {
            return Vec::new();
        }
        tracing::warn!("pictures of pages go through memory");
        let pages = desk.open.iter_mut();
        pages
            .filter_map(|(id, page)| Some((*id, page.browser.take()?)))
            .collect()
    });
    for (id, browser) in pages.unwrap_or_default() {
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
        create(id);
    }
}

fn act(id: PageId, input: Input) {
    if matches!(input, Input::Release) {
        // Whichever frame has the mouse: only one does.
        let browser = with(id, |page| page.browser.clone()).flatten();
        if let Some(browser) = browser {
            for frame in guests(&browser) {
                let mut message = renderer::message(RELEASE, &[], None);
                frame.send_process_message(ProcessId::RENDERER, message.as_mut());
            }
        }
        return;
    }
    let Some(host) = host(id) else {
        return;
    };
    if let Some(mut mouse) = with(id, |page| page.mouse) {
        mouse.hand_on(&host, input);
        with(id, |page| page.mouse = mouse);
    }
}

/// The frames of others in a page.
fn guests(browser: &Browser) -> Vec<Frame> {
    let mut names = cef::CefStringList::new();
    browser.frame_identifiers(Some(&mut names));
    names
        .into_iter()
        .filter_map(|name| browser.frame_by_identifier(Some(&CefString::from(name.as_str()))))
        .filter(|frame| frame.is_main() == 0)
        .collect()
}

/// How a page is heard.
#[derive(Clone)]
struct Sound {
    device: Device,
    handler: AudioHandler,
    is_mute: bool,
}

/// What CEF asks about a page. All of it is made once.
#[derive(Clone)]
struct Handlers {
    painter: RenderHandler,
    display: DisplayHandler,
    requests: RequestHandler,
    life: LifeSpanHandler,
    permissions: PermissionHandler,
    downloads: DownloadHandler,
    files: DialogHandler,
    dialogs: JsdialogHandler,
    menus: ContextMenuHandler,
}

impl Handlers {
    fn new(guard: &Arc<Guard>, screen: &Arc<Screen>) -> Self {
        Self {
            painter: Painter::new(screen.clone()),
            display: Display::new(screen.clone()),
            requests: Requests::new(guard.clone()),
            life: Life::new(guard.clone()),
            permissions: Permissions::new(),
            downloads: Downloads::new(),
            files: Files::new(),
            dialogs: Dialogs::new(),
            menus: Menus::new(),
        }
    }
}

wrap_client! {
    struct PageClient {
        id: PageId,
        news: News,
        game: Option<mpsc::Sender<Told>>,
        sound: Sound,
        handlers: Handlers,
    }

    impl Client {
        fn audio_handler(&self) -> Option<AudioHandler> {
            // Asked for whenever a sound begins.
            let is_taken = self.sound.device.is_chosen() && !self.sound.is_mute;
            is_taken.then(|| self.sound.handler.clone())
        }

        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.handlers.painter.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.handlers.display.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.handlers.requests.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.handlers.life.clone())
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(self.handlers.permissions.clone())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.handlers.downloads.clone())
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(self.handlers.files.clone())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(self.handlers.dialogs.clone())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.handlers.menus.clone())
        }

        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            // Players have nothing to say.
            let (Some(game), Some(frame), Some(message)) = (&self.game, frame, message) else {
                return 0;
            };
            let Some(words) = message.argument_list() else {
                return 0;
            };
            let word = |at| read(&words.string(at));
            match (read(&message.name()).as_str(), frame.is_main() == 1) {
                (SAY, true) => {
                    let said = Told::Said(word(0), renderer::bytes(message, 1));
                    if let Err(TrySendError::Full(_)) = game.try_send(said) {
                        tracing::warn!("a game says too much");
                    }
                }
                (GRAB, false) => {
                    self.news.tell(PageNews::Grab(self.id, word(0) == "yes"));
                }
                _ => return 0,
            }
            1
        }
    }
}
