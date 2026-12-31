//! Everything that the user interface asks of the phone.

use std::{any::Any, cell::Cell, path::PathBuf, rc::Rc, sync::Arc};

use dioxus::prelude::{DragData, MountedData};
use parking_lot::Mutex;
use reqwest::Client;
use tokio::sync::{Notify, watch};
use veyvox_call::quality::Effort;
use veyvox_client::{
    Origin, Token,
    files::{Content, Outbound, Place},
};
use veyvox_java::{
    Looks, Permission, Question, Strength, Told,
    bridge::{self, Listening},
};
use veyvox_locale::{Catalog, Language};
use veyvox_native::{
    attachments::{self, Attachments},
    fields,
    files::Files,
    inbox::Calls,
    resources::Resources,
    sounds::Sounds,
};
use veyvox_ui::{
    Allowed, Area, Autostart, Call, Detector, Field, GlobalKeys, Host, KeyPress, Keybind, Machine,
    Notice, Notices, OngoingCall, Percent, Permit, Permits, Prepared, Push, ScreenKeyboard,
    Settings, Shown, Tastes, TextSpot, UpdateState, UpdateWay, Wait, Wanted, Which, WindowShape,
    WindowState,
};

use crate::{
    files, keyboard::Keyboard, labels::labels, notices, push::Subscriber, secrets::Secrets,
};

/// This phone, for the user interface.
pub(crate) struct Phone {
    pub(crate) attachments: Attachments,
    pub(crate) files: Files,
    pub(crate) http: Client,
    pub(crate) keyboard: Keyboard,
    pub(crate) outside: Client,
    pub(crate) resources: Resources,
    pub(crate) secrets: Secrets,
    /// Where Android may remove files when there is no room.
    pub(crate) spare: PathBuf,
    pub(crate) sounds: Sounds,
    pub(crate) system: System,
}

/// What Java tells of the phone, and what the app told it.
pub(crate) struct System {
    pub(crate) calls: Calls,
    looks: Arc<Mutex<Looks>>,
    window: watch::Sender<WindowState>,
    /// How many things are open that going back closes.
    depth: Arc<Mutex<usize>>,
    /// How many times as large as usual the page is.
    scale: Cell<f64>,
    room: Cell<Option<f64>>,
    keys: watch::Sender<GlobalKeys>,
    updates: watch::Sender<UpdateState>,
    effort: watch::Sender<Effort>,
    /// Another app wants something sent from here.
    pub(crate) handed: Arc<Notify>,
    _listening: Listening,
}

const UNSEEN: WindowState = WindowState {
    is_visible: false,
    is_in_front: false,
    shape: WindowShape::Free,
};

impl System {
    /// Listens from now on.
    pub(crate) fn new() -> Self {
        let calls = Calls::default();
        let looks = Arc::new(Mutex::new(Looks::default()));
        let window = watch::Sender::new(UNSEEN);
        let effort = watch::Sender::new(Effort::Full);
        let depth = Arc::new(Mutex::new(0));
        let handed = Arc::new(Notify::new());
        let listening = bridge::listen({
            let (calls, looks) = (calls.clone(), Arc::clone(&looks));
            let (window, depth) = (window.clone(), Arc::clone(&depth));
            let (handed, effort) = (Arc::clone(&handed), effort.clone());
            move |told| match told {
                Told::Strength { effort: next } => {
                    tracing::info!(effort = ?next, "how much the phone can do");
                    effort.send_replace(match next {
                        Strength::Full => Effort::Full,
                        Strength::Spare => Effort::Spare,
                        Strength::Least => Effort::Least,
                    });
                }
                Told::Looks(next) => {
                    window.send_if_modified(|state| {
                        let has_changed = state.is_visible != next.is_seen;
                        state.is_visible = next.is_seen;
                        has_changed
                    });
                    let mut looks = looks.lock();
                    let has_other_colours =
                        (looks.is_light, looks.less_motion) != (next.is_light, next.less_motion);
                    let comes_back = next.is_seen && !looks.is_seen;
                    *looks = next.clone();
                    drop(looks);
                    if has_other_colours {
                        calls.tell(Call::Looks);
                    }
                    if comes_back {
                        // Android stops connections of apps that nobody sees.
                        calls.tell(Call::Check {
                            network_changed: false,
                        });
                    }
                }
                Told::Back => {
                    if *depth.lock() > 0 {
                        calls.tell(Call::Back);
                    } else {
                        bridge::order(&Question::Leave);
                    }
                }
                Told::Handed => handed.notify_one(),
                Told::Pressed {
                    button,
                    about,
                    text,
                } => {
                    if let Some(call) = notices::pressed(*button, about, text) {
                        calls.tell(call);
                    }
                }
                _ => {}
            }
        });
        Self {
            calls,
            looks,
            window,
            effort,
            depth,
            handed,
            scale: Cell::new(1.0),
            room: Cell::default(),
            keys: watch::Sender::default(),
            updates: watch::Sender::default(),
            _listening: listening,
        }
    }
}

impl Phone {
    /// The window has the keyboard now, or not any more.
    pub(crate) fn set_attention(&self, has_attention: bool) {
        self.system.window.send_if_modified(|state| {
            let has_changed = state.is_in_front != has_attention;
            state.is_in_front = has_attention;
            has_changed
        });
    }

    /// The keyboard of the screen leaves this much of the height, in pixels of a page that is as
    /// large as usual.
    pub(crate) fn set_room(&self, room: Option<f64>) {
        self.system.room.set(room);
        let scale = self.system.scale.get();
        self.keyboard.set_room(room.map(|room| room / scale));
    }
}

impl Host for Phone {
    fn http(&self) -> Client {
        self.http.clone()
    }

    fn outside_http(&self) -> Client {
        self.outside.clone()
    }

    fn only_server(&self) -> Option<Origin> {
        None
    }

    fn address(&self) -> Option<String> {
        None
    }

    fn show_address(&self, _path: &str, _is_step: bool) {}

    fn is_mac(&self) -> bool {
        false
    }

    fn languages(&self) -> Vec<String> {
        self.system.looks.lock().languages.clone()
    }

    fn is_light(&self) -> bool {
        self.system.looks.lock().is_light
    }

    fn tastes(&self) -> Tastes {
        Tastes {
            less_motion: self.system.looks.lock().less_motion,
            less_glass: false,
        }
    }

    fn load(&self, name: &str) -> Option<String> {
        self.files.read(name)
    }

    fn save(&self, name: &str, text: String) {
        self.files.write(name, text);
    }

    fn detector(&self) -> Option<Rc<dyn Detector>> {
        None
    }

    fn token(&self, server: &Origin) -> Wait<Option<Token>> {
        Box::pin(self.secrets.clone().read(server.clone()))
    }

    fn keep_token(&self, server: &Origin, token: Option<Token>) {
        self.secrets.keep(server, token);
    }

    fn open_link(&self, address: &str) {
        open_link(address);
    }

    fn copy(&self, text: String) {
        bridge::order(&Question::Copy { text: &text });
    }

    fn copy_picture(&self, address: &str) -> Wait<bool> {
        let (resources, address) = (self.resources.clone(), address.to_owned());
        let spare = self.spare.clone();
        Box::pin(async move {
            match resources.picture(&address).await {
                Ok(file) => files::copy_picture(spare, file.into()).await,
                Err(error) => {
                    tracing::warn!(%error, "a picture did not arrive");
                    false
                }
            }
        })
    }

    fn choose_files(&self) -> Wait<Vec<Outbound>> {
        Box::pin(files::choose(self.attachments.clone(), None))
    }

    fn choose_file(&self, wanted: Wanted) -> Wait<Option<Outbound>> {
        let chosen = files::choose(self.attachments.clone(), Some(wanted));
        Box::pin(async move { chosen.await.pop() })
    }

    fn read(&self, file: &Outbound) -> Wait<Option<Vec<u8>>> {
        Box::pin(attachments::read(file.clone()))
    }

    fn open_sound(&self, file: &Outbound) -> Wait<Option<Rc<[f32]>>> {
        let (sounds, file) = (self.sounds.clone(), file.clone());
        Box::pin(async move { sounds.read(file).await.map(Rc::from) })
    }

    fn kept_sound(&self, name: &str) -> Wait<Option<String>> {
        let (sounds, name) = (self.sounds.clone(), name.to_owned());
        Box::pin(async move { sounds.kept(&name).await })
    }

    fn keep_sound(&self, name: &str, file: Vec<u8>) -> Wait<Option<String>> {
        let (sounds, name) = (self.sounds.clone(), name.to_owned());
        Box::pin(async move { sounds.keep(&name, file).await })
    }

    fn open_picture(&self, file: &Outbound) -> Wait<Option<Shown>> {
        let (attachments, file) = (self.attachments.clone(), file.clone());
        Box::pin(async move { attachments.open_picture(file).await })
    }

    fn cut_picture(&self, file: &Outbound, area: Area, most: Option<u32>) -> Wait<Option<Vec<u8>>> {
        let (attachments, file) = (self.attachments.clone(), file.clone());
        Box::pin(async move { attachments.cut(file, area, most).await })
    }

    fn choose_place(&self, name: &str) -> Wait<Option<Place>> {
        Box::pin(files::place(self.spare.clone(), name.to_owned()))
    }

    fn deliver(&self, place: &Place) -> Wait<bool> {
        Box::pin(files::deliver(place.clone()))
    }

    fn dropped_files(&self, _event: &DragData) -> Vec<Outbound> {
        Vec::new()
    }

    fn copied_files(&self) -> Wait<Vec<Outbound>> {
        Box::pin(files::copied(self.attachments.clone()))
    }

    fn prepare(
        &self,
        file: Outbound,
        may_shrink: bool,
        percent: Percent,
    ) -> Wait<Option<Prepared>> {
        let attachments = self.attachments.clone();
        Box::pin(async move { attachments.prepare(file, may_shrink, &*percent).await })
    }

    fn forget_file(&self, file: &Outbound) {
        if let Content::File(place) = &file.content {
            self.attachments.forget(place.path());
        }
    }

    fn selected_text(&self, element: &MountedData) -> Option<String> {
        fields::selected_text(element)
    }

    fn title_under_mouse(&self, element: &MountedData) -> Option<String> {
        fields::title_under_mouse(element)
    }

    fn field(&self, element: &MountedData) -> Option<Field> {
        fields::field(element)
    }

    fn text_at(&self, page: &Rc<MountedData>, x: f64, y: f64) -> Option<TextSpot> {
        fields::text_at(page, x, y)
    }

    fn is_writing(&self, element: &MountedData) -> bool {
        fields::is_writing(element)
    }

    fn write(&self, element: &MountedData, text: &str, caret: usize) {
        fields::write(element, text, caret);
    }

    fn show_pictures_of(&self, server: &Origin) {
        self.resources.come_from(server.clone());
    }

    fn set_scale(&self, element: &MountedData, scale: f32, least_width: f32) -> f64 {
        fields::set_scale(element, scale, least_width);
        self.system.scale.set(scale.into());
        self.set_room(self.system.room.get());
        1.0
    }

    fn hold_list(&self, _list: &MountedData) -> Option<Rc<dyn Any>> {
        None
    }

    fn is_touched(&self) -> bool {
        true
    }

    fn screen(&self) -> Option<(f64, f64)> {
        Some(self.system.looks.lock().screen)
    }

    fn screen_keyboard(&self) -> Option<watch::Receiver<ScreenKeyboard>> {
        Some(self.keyboard.state())
    }

    fn set_depth(&self, depth: usize) {
        *self.system.depth.lock() = depth;
    }

    fn pixels(&self, element: &MountedData) -> f64 {
        fields::pixels(element)
    }

    fn set_full_screen(&self, is_full: bool) {
        bridge::order(&Question::FullScreen { is_full });
    }

    fn set_colors(&self, is_light: bool) {
        bridge::order(&Question::Colours { is_light });
    }

    fn has_attention(&self) -> bool {
        let state = *self.system.window.borrow();
        state.is_visible && state.is_in_front
    }

    fn show_waiting(&self, _count: u32) {}

    fn set_language(&self, language: Language) {
        bridge::order(&Question::Labels {
            labels: labels(&Catalog::load(language)),
        });
    }

    fn first_catalog(&self) -> Catalog {
        Catalog::load(Settings::load(self).language(self))
    }

    fn catalog(&self, language: Language) -> Wait<Option<Catalog>> {
        Box::pin(std::future::ready(Some(Catalog::load(language))))
    }

    fn next_call(&self) -> Wait<Call> {
        Box::pin(self.system.calls.next())
    }

    fn notices(&self) -> Notices {
        notices(self.permits())
    }

    fn ask_for_notices(&self) -> Wait<Notices> {
        Box::pin(async move {
            allow(Permission::Notices).await;
            notices(permits())
        })
    }

    fn permits(&self) -> Option<Permits> {
        permits()
    }

    fn allow(&self, permit: Permit) -> Wait<()> {
        Box::pin(allow(match permit {
            Permit::Notices => Permission::Notices,
            Permit::Bluetooth => Permission::Bluetooth,
        }))
    }

    fn open_settings(&self) {
        bridge::order(&Question::OpenSettings);
    }

    fn notify(&self, notice: Notice) {
        notices::show(&notice, false);
    }

    fn withdraw(&self, which: Which) {
        notices::withdraw(&which);
    }

    fn show_call(&self, call: Option<OngoingCall>) {
        notices::show_call(call.as_ref());
    }

    fn keeps_camera(&self) -> bool {
        false
    }

    fn push(&self) -> Option<Rc<dyn Push>> {
        Some(Rc::new(Subscriber))
    }

    fn machine(&self) -> Wait<Option<Machine>> {
        Box::pin(std::future::ready(None))
    }

    fn autostart(&self) -> Wait<Option<Autostart>> {
        Box::pin(std::future::ready(None))
    }

    fn set_autostart(&self, _autostart: Autostart) -> Wait<Option<Autostart>> {
        Box::pin(std::future::ready(None))
    }

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    fn update_way(&self) -> Option<UpdateWay> {
        None
    }

    fn updates(&self) -> watch::Receiver<UpdateState> {
        self.system.updates.subscribe()
    }

    fn update_trouble(&self) -> Option<String> {
        None
    }

    fn check_for_update(&self) {}

    fn install_update(&self) {}

    fn window(&self) -> watch::Receiver<WindowState> {
        self.system.window.subscribe()
    }

    fn effort(&self) -> watch::Receiver<Effort> {
        self.system.effort.subscribe()
    }

    fn global_keys(&self) -> watch::Receiver<GlobalKeys> {
        self.system.keys.subscribe()
    }

    fn follow_keys(&self, _keys: &[Keybind]) {}

    fn next_key(&self) -> Wait<KeyPress> {
        Box::pin(std::future::pending())
    }

    fn allow_keys(&self) {}
}

/// `None` if Java cannot say it, which the log explains.
fn permits() -> Option<Permits> {
    let permits: veyvox_java::Permits = bridge::ask(&Question::Permits)?;
    Some(Permits {
        notices: allowed(permits.notices),
        microphone: allowed(permits.microphone),
        camera: allowed(permits.camera),
        bluetooth: permits.bluetooth.map(allowed),
    })
}

const fn allowed(allowed: veyvox_java::Allowed) -> Allowed {
    match allowed {
        veyvox_java::Allowed::Yes => Allowed::Yes,
        veyvox_java::Allowed::NotAsked => Allowed::NotAsked,
        veyvox_java::Allowed::No => Allowed::No,
        veyvox_java::Allowed::OnlyInSettings => Allowed::OnlyInSettings,
    }
}

fn notices(permits: Option<Permits>) -> Notices {
    match permits.map(|permits| permits.notices) {
        None => Notices::Missing,
        Some(Allowed::Yes) => Notices::Ready,
        Some(Allowed::OnlyInSettings) => Notices::Blocked,
        Some(Allowed::NotAsked | Allowed::No) => Notices::Unasked,
    }
}

/// Asks the person, who may take a while.
async fn allow(permission: Permission) {
    let asked = move || Ok(bridge::ask::<bool>(&Question::Allow { permission }));
    attachments::done(asked).await;
}

/// Shows a page in the browser. Nothing but pages and mail is ever opened: a message must
/// not be able to start another app.
pub(crate) fn open_link(address: &str) {
    let is_page = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme));
    if is_page {
        bridge::order(&Question::Open { address });
    } else {
        tracing::warn!("not a page, and not opened");
    }
}
