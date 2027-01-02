//! What the clients need from where they run.

use std::{any::Any, ops::Range, pin::Pin, rc::Rc, time::Duration};

use dioxus::prelude::*;
use tokio::sync::watch;
use veyvox_call::quality::Effort;
use veyvox_client::{
    Origin, Token,
    files::{Outbound, Place},
};
use veyvox_locale::{Catalog, Language};

use crate::{
    activity::Detector,
    keys::Keybind,
    system::{
        Autostart, Call, GlobalKeys, KeyPress, Machine, Notice, Notices, OngoingCall, Permit,
        Permits, Push, ScreenKeyboard, Tastes, TitleBar, UpdateState, UpdateWay, Which,
        WindowOrder, WindowState,
    },
};

/// Something that takes a while. Whoever shows things never waits for it.
pub type Wait<T> = Pin<Box<dyn Future<Output = T>>>;

/// Hears how much of a hundred is done.
pub type Percent = Rc<dyn Fn(u8)>;

/// After this something new is where it belongs, and a new field has a caret.
pub(crate) const FRAME: Duration = Duration::from_millis(16);

/// What is held to paste something.
pub(crate) fn command(host: &dyn Host) -> Modifiers {
    if host.is_mac() {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    }
}

/// What a text field does not say in its events.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The bytes of its text that are selected, or an empty range at the caret.
    pub selection: Range<usize>,
    /// How far its text is scrolled down.
    pub scroll: f32,
    /// How far the caret is from its left edge.
    pub caret_x: f32,
}

/// A file that can go with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// What is sent. For a photo it can be another, lighter file.
    pub file: Outbound,
    /// The address of a small picture of it, if it is one.
    pub preview: Option<String>,
}

/// What somebody is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// A picture of any kind that can be shown.
    Picture,
    /// A sound of any kind that can be played.
    Sound,
}

/// What a menu does with a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEdit {
    /// Takes the last change back.
    Undo,
    /// Makes it again.
    Redo,
    /// Copies what is selected and removes it.
    Cut,
    /// Copies what is selected.
    Copy,
    /// Writes what was copied.
    Paste,
    /// Selects all of it.
    SelectAll,
}

/// A text that somebody asks for a menu of.
#[derive(Clone)]
pub enum TextSpot {
    /// What is selected on the page.
    Selected(String),
    /// A field.
    Field {
        /// What can be done with it now.
        possible: Vec<TextEdit>,
        /// Gives it the focus, and does something with it.
        edit: Rc<dyn Fn(Option<TextEdit>)>,
    },
}

/// A picture that is not at the server yet, to be shown large.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The address of what is shown. It can have fewer pixels than the picture.
    pub address: String,
    /// How wide the picture is.
    pub width: u32,
    /// How high it is.
    pub height: u32,
}

/// A part of a picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// How far it is from the left.
    pub x: u32,
    /// How far it is from the top.
    pub y: u32,
    /// How wide it is.
    pub width: u32,
    /// How high it is.
    pub height: u32,
}

/// The computer, browser or phone.
pub trait Host {
    /// How to ask servers.
    fn http(&self) -> reqwest::Client;

    /// How to ask anybody else. They do not learn who is signed in.
    fn outside_http(&self) -> reqwest::Client;

    /// The server that this was loaded from and that it only talks to. `None` if somebody
    /// chooses one.
    fn only_server(&self) -> Option<Origin>;

    /// What the address bar says below the server. `None` if there is none.
    fn address(&self) -> Option<String>;

    /// Writes into the address bar. `is_step` keeps what it said, for whoever goes back.
    fn show_address(&self, path: &str, is_step: bool);

    /// Whether this is a computer or phone by Apple, where other keys are held for the same.
    fn is_mac(&self) -> bool;

    /// The languages of whoever uses it, best first, such as `pt-BR`.
    fn languages(&self) -> Vec<String>;

    /// Whether it is set to light colours. Asked again after [`Call::Looks`].
    fn is_light(&self) -> bool;

    /// What somebody told the system that they want less of. Asked again after
    /// [`Call::Looks`].
    fn tastes(&self) -> Tastes;

    /// What was kept under this name.
    fn load(&self, name: &str) -> Option<String>;

    /// Keeps something that is no secret. Comes back at once.
    fn save(&self, name: &str, text: String);

    /// The session at a server that was kept.
    fn token(&self, server: &Origin) -> Wait<Option<Token>>;

    /// Keeps the session at a server where only this account can read it, or forgets it.
    fn keep_token(&self, server: &Origin, token: Option<Token>);

    /// Shows an address in the browser.
    fn open_link(&self, address: &str);

    /// Copies a text.
    fn copy(&self, text: String);

    /// Copies the picture at this address. Says whether it worked.
    fn copy_picture(&self, address: &str) -> Wait<bool>;

    /// Lets somebody choose files to send.
    fn choose_files(&self) -> Wait<Vec<Outbound>>;

    /// Lets somebody choose one file of a kind.
    fn choose_file(&self, wanted: Wanted) -> Wait<Option<Outbound>>;

    /// Everything in a file, if it can be read.
    fn read(&self, file: &Outbound) -> Wait<Option<Vec<u8>>>;

    /// Every moment of a sound that somebody chose, with one channel at
    /// [`SOUND_RATE`](veyvox_protocol::soundboard::SOUND_RATE). `None` if it cannot be read or
    /// is too long.
    fn open_sound(&self, file: &Outbound) -> Wait<Option<Rc<[f32]>>>;

    /// Where a sound of [`Host::keep_sound`] is, if it still is.
    fn kept_sound(&self, name: &str) -> Wait<Option<String>>;

    /// Keeps a sound for a while, and says where, so that calls can play it. Under a name
    /// that had another one before, that one is gone.
    fn keep_sound(&self, name: &str, file: Vec<u8>) -> Wait<Option<String>>;

    /// Opens a picture that somebody chose. `None` if it is none.
    fn open_picture(&self, file: &Outbound) -> Wait<Option<Shown>>;

    /// Cuts out a part of a picture, with no side longer than `most`. `None` if it cannot be
    /// read.
    fn cut_picture(&self, file: &Outbound, area: Area, most: Option<u32>) -> Wait<Option<Vec<u8>>>;

    /// Lets somebody choose where to save a file with this name.
    fn choose_place(&self, name: &str) -> Wait<Option<Place>>;

    /// A file is whole at the place that [`Host::choose_place`] gave. Puts it where the system
    /// has what was saved, if that is somewhere else. Whether it got there.
    fn deliver(&self, _place: &Place) -> Wait<bool> {
        Box::pin(std::future::ready(true))
    }

    /// The files that somebody let go of over a page.
    fn dropped_files(&self, event: &DragData) -> Vec<Outbound>;

    /// Files and pictures that were copied, to be sent. Text is not among them.
    fn copied_files(&self) -> Wait<Vec<Outbound>>;

    /// Looks at a file before it is sent, and makes a photo or a film lighter if it
    /// `may_shrink`. How far it is with a film goes to `percent`. `None` if it cannot be read.
    fn prepare(&self, file: Outbound, may_shrink: bool, percent: Percent)
    -> Wait<Option<Prepared>>;

    /// A file is not needed any more to be sent. It is only removed if this app made it.
    fn forget_file(&self, file: &Outbound);

    /// What is selected on the page this element is on.
    fn selected_text(&self, element: &MountedData) -> Option<String>;

    /// What the `title` says of what is under the mouse, on the page this element is on.
    fn title_under_mouse(&self, element: &MountedData) -> Option<String>;

    /// The text field at this place, if it is one.
    fn field(&self, element: &MountedData) -> Option<Field>;

    /// The text at this place of the page this element is on, for a menu. `None` if there is
    /// none, or if something else has a menu for it, as browsers do.
    fn text_at(&self, page: &Rc<MountedData>, x: f64, y: f64) -> Option<TextSpot> {
        let _ = (page, x, y);
        None
    }

    /// Whether somebody writes on the page this element is on: a field has the focus.
    fn is_writing(&self, element: &MountedData) -> bool;

    /// Puts a text into a field, with the caret at this byte of it.
    fn write(&self, element: &MountedData, text: &str, caret: usize);

    /// Says which server pictures come from, for addresses without one.
    fn show_pictures_of(&self, server: &Origin);

    /// Shows everything on the page this element is on so many times as large as usual, with
    /// sharp text. Less than that if else fewer than `least_width` pixels of the page fit in
    /// the window. Called again whenever the window has another size. Says how many of the
    /// pixels in which places are measured one of the page has then.
    fn set_scale(&self, element: &MountedData, scale: f32, least_width: f32) -> f64;

    /// Lets a list with `data-scroll-anchor` hold still while its content changes, for as
    /// long as the answer is kept. `None` if it does so by itself.
    fn hold_list(&self, list: &MountedData) -> Option<Rc<dyn Any>>;

    /// Whether a finger is what this is mostly used with, as on a phone or tablet. Asked
    /// again after [`Call::Touch`].
    fn is_touched(&self) -> bool {
        false
    }

    /// How wide and high the whole screen is, in the pixels that places are measured in.
    /// `None` where that says nothing about the window.
    fn screen(&self) -> Option<(f64, f64)> {
        None
    }

    /// The keyboard on the screen, now and from now on. `None` where there is a real one.
    fn screen_keyboard(&self) -> Option<watch::Receiver<ScreenKeyboard>> {
        None
    }

    /// Says how many things are open that going back closes, one [`Call::Back`] each. With
    /// none it does what it always does.
    fn set_depth(&self, _depth: usize) {}

    /// How many pixels of the screen one of the page is.
    fn pixels(&self, element: &MountedData) -> f64;

    /// Covers the whole screen with the window, or ends that.
    fn set_full_screen(&self, is_full: bool);

    /// Whether the colours of the app are dark on light, for what the system draws around it.
    /// Called at the start and whenever it changes.
    fn set_colors(&self, is_light: bool);

    /// Whether somebody uses the window now: it is there, and it gets the keys.
    fn has_attention(&self) -> bool;

    /// Says how much waits for somebody ([`World::waiting`]), for the icon of the app.
    ///
    /// [`World::waiting`]: veyvox_client::world::World::waiting
    fn show_waiting(&self, count: u32);

    /// Says in which language to write what the system shows for the app, such as the menu
    /// of its icon in the tray. Called at the start and whenever it changes.
    fn set_language(&self, language: Language);

    /// The texts in [the language to show](crate::Settings::language), which are there before
    /// anything is drawn.
    fn first_catalog(&self) -> Catalog;

    /// The texts in another one. `None` if they cannot be had at the moment.
    fn catalog(&self, language: Language) -> Wait<Option<Catalog>>;

    /// What finds out what somebody does here, or `None` where nothing can.
    fn detector(&self) -> Option<Rc<dyn Detector>>;

    /// The next thing that happened outside of the window. Asked again after every answer,
    /// by one caller. It waits for as long as nothing happens. For [`Call::ChooseServer`]
    /// and [`Call::Open`] the window has to come to the front first.
    fn next_call(&self) -> Wait<Call>;

    /// Whether the system shows notifications. Asked whenever it matters: somebody can
    /// change it in the settings of the system.
    fn notices(&self) -> Notices;

    /// What the phone lets the app do. `None` on everything else, which has no page for it.
    fn permits(&self) -> Option<Permits> {
        None
    }

    /// Asks the person for something, if that can change it.
    fn allow(&self, _permit: Permit) -> Wait<()> {
        Box::pin(std::future::ready(()))
    }

    /// Opens what the phone lets somebody choose for the app.
    fn open_settings(&self) {}

    /// Shows the call that goes on outside of the window, or that there is none any more, where
    /// the system has a place for it. It can say [`Call::Pressed`] then.
    fn show_call(&self, _call: Option<OngoingCall>) {}

    /// Whether the camera goes on while nobody sees the window. Phones do not let it.
    fn keeps_camera(&self) -> bool {
        true
    }

    /// Asks somebody whether the system may show notifications, if nobody did, and says how it
    /// is then. Only for whoever just pressed something: else browsers refuse it.
    fn ask_for_notices(&self) -> Wait<Notices>;

    /// Shows a notification. Whoever calls this looked at [`Settings`](crate::Settings)
    /// before. Nothing happens where there are none.
    fn notify(&self, notice: Notice);

    /// Takes away these of the notifications that are still there.
    fn withdraw(&self, which: Which);

    /// How to be reached while the app is closed, or `None` where nobody can.
    fn push(&self) -> Option<Rc<dyn Push>>;

    /// What computer this is, or `None` for an app, which is there already.
    fn machine(&self) -> Wait<Option<Machine>>;

    /// How the app starts with the computer, or `None` where it cannot. The system knows it,
    /// so it is not among the settings.
    fn autostart(&self) -> Wait<Option<Autostart>>;

    /// Changes how the app starts with the computer, and says how it is then, which is as
    /// before if the system said no.
    fn set_autostart(&self, autostart: Autostart) -> Wait<Option<Autostart>>;

    /// The version of the app.
    fn version(&self) -> String;

    /// How new versions get here, or `None` where nothing is known about them.
    fn update_way(&self) -> Option<UpdateWay>;

    /// How far an update is, now and from now on. Looking for one at the start and from
    /// time to time is up to the host.
    fn updates(&self) -> watch::Receiver<UpdateState>;

    /// Why the last try to get a new version failed, in English, for whoever asks for help.
    fn update_trouble(&self) -> Option<String>;

    /// Looks for a new version at once. What comes of it is in [`Host::updates`].
    fn check_for_update(&self);

    /// Ends the app, installs the version that is [`Ready`](UpdateState::Ready), and starts
    /// it.
    fn install_update(&self);

    /// Whether the start waits for a new version, which is installed as soon as it is there, now
    /// and from now on.
    fn waits_for_update(&self) -> watch::Receiver<bool> {
        watch::channel(false).1
    }

    /// Goes on with the start. The new version comes in the background.
    fn open_without_update(&self) {}

    /// How the window is, now and from now on.
    fn window(&self) -> watch::Receiver<WindowState>;

    /// The bar on top of the window, if the app draws it.
    fn title_bar(&self) -> Option<TitleBar> {
        None
    }

    /// Does something with the window that somebody asked for in that bar.
    fn order_window(&self, _order: WindowOrder) {}

    /// How much this device can do at the moment. Computers always do everything.
    fn effort(&self) -> watch::Receiver<Effort> {
        watch::channel(Effort::Full).1
    }

    /// Whether keys are heard while another window is in front, now and from now on.
    fn global_keys(&self) -> watch::Receiver<GlobalKeys>;

    /// Says which keys to listen to, in place of those before. Called at the start and
    /// whenever somebody chose others.
    fn follow_keys(&self, keys: &[Keybind]);

    /// The next time that keys of [`Host::follow_keys`] go down or up, in whatever window.
    /// For a call, which asks for as long as it goes on. What happened while nobody asked
    /// is forgotten.
    fn next_key(&self) -> Wait<KeyPress>;

    /// Asks the system to let the app hear keys ([`GlobalKeys::NotAllowed`]), or to show
    /// whoever sits there its own choice of keys ([`GlobalKeys::OfSystem`]).
    fn allow_keys(&self);
}

/// Where this runs.
pub(crate) fn use_host() -> Rc<dyn Host> {
    use_context::<Rc<dyn Host>>()
}

/// The time, in milliseconds since 1970.
pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
