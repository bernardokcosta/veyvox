//! Everything that the user interface asks of the computer.

use dioxus::{
    html::HasFileData as _,
    prelude::{DragData, MountedData},
};
use dioxus_native::winit::{
    monitor::Fullscreen,
    window::{Theme, Window},
};
use parking_lot::Mutex;
use reqwest::Client;
use std::{any::Any, mem::replace, rc::Rc, sync::Arc};
use tokio::sync::watch;
use veyvox_client::{
    Origin, Token,
    files::{Content, Outbound, Place},
};
use veyvox_locale::{Catalog, Language};
use veyvox_native::{
    attachments::{self, Attachments},
    fields::{self, outbound},
    files::Files,
    resources::Resources,
    sounds::Sounds,
};
use veyvox_platform::{frame::let_fill_screen, identity::Identity, looks::Looks};
use veyvox_ui::{
    Area, Autostart, Call, Detector, Field, GlobalKeys, Host, KeyPress, Keybind, Machine, Notice,
    Notices, Percent, Prepared, Push, Settings, Shown, Tastes, TextSpot, TitleBar, UpdateState,
    UpdateWay, Wait, Wanted, Which, WindowOrder, WindowShape, WindowState,
};

use crate::{
    clipboard::{Clipboard, Copied},
    dialogs::Dialogs,
    keychain::Keychain,
    shell::{Grip, Order},
    system::System,
    update::Updater,
};

/// This computer, for the user interface.
pub(crate) struct Computer {
    pub(crate) attachments: Attachments,
    pub(crate) clipboard: Clipboard,
    pub(crate) detector: Rc<dyn Detector>,
    pub(crate) dialogs: Dialogs,
    pub(crate) files: Files,
    /// Holds the window with the mouse.
    pub(crate) grip: Grip,
    pub(crate) http: Client,
    /// Which app this is for the system.
    pub(crate) identity: Identity,
    pub(crate) keychain: Keychain,
    pub(crate) outside: Client,
    pub(crate) resources: Resources,
    pub(crate) sounds: Sounds,
    pub(crate) system: System,
    pub(crate) theme: Arc<Mutex<Option<Theme>>>,
    pub(crate) tastes: Arc<Mutex<Tastes>>,
    pub(crate) updater: Updater,
}

impl Computer {
    /// Says in which window everything is.
    pub(crate) fn set_window(&self, window: Arc<dyn Window>) {
        *self.theme.lock() = window.theme();
        self.ask_for_tastes();
        let_fill_screen(&window);
        self.dialogs.belong_to(window);
    }

    /// The system goes to other colours.
    pub(crate) fn set_theme(&self, theme: Theme) {
        *self.theme.lock() = Some(theme);
        self.system.calls.tell(Call::Looks);
    }

    /// Finds out what somebody told the system about how apps shall look.
    fn ask_for_tastes(&self) {
        let (tastes, calls) = (Arc::clone(&self.tastes), self.system.calls.clone());
        let looks = Looks::read();
        tokio::spawn(async move {
            let looks = looks.await;
            let next = Tastes {
                less_motion: looks.less_motion,
                less_glass: looks.less_glass,
            };
            if replace(&mut *tastes.lock(), next) != next {
                calls.tell(Call::Looks);
            }
        });
    }

    pub(crate) fn window(&self) -> Option<Arc<dyn Window>> {
        self.dialogs.window()
    }

    /// It is about to go.
    pub(crate) fn forget_window(&self) {
        self.dialogs.forget_window();
    }

    /// Says whether somebody uses the window now.
    pub(crate) fn set_attention(&self, has_attention: bool) {
        self.system.set_attention(has_attention);
        if has_attention {
            // They may come from the settings of the system.
            self.ask_for_tastes();
        }
    }
}

impl Host for Computer {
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
        cfg!(target_os = "macos")
    }

    fn languages(&self) -> Vec<String> {
        sys_locale::get_locales().collect()
    }

    fn is_light(&self) -> bool {
        *self.theme.lock() == Some(Theme::Light)
    }

    fn tastes(&self) -> Tastes {
        *self.tastes.lock()
    }

    fn load(&self, name: &str) -> Option<String> {
        self.files.read(name)
    }

    fn save(&self, name: &str, text: String) {
        self.files.write(name, text);
    }

    fn detector(&self) -> Option<Rc<dyn Detector>> {
        Some(Rc::clone(&self.detector))
    }

    fn token(&self, server: &Origin) -> Wait<Option<Token>> {
        let (keychain, server) = (self.keychain.clone(), server.clone());
        Box::pin(async move { keychain.read(&server).await })
    }

    fn keep_token(&self, server: &Origin, token: Option<Token>) {
        self.keychain.write(server, token);
    }

    fn open_link(&self, address: &str) {
        open_link(address);
    }

    fn copy(&self, text: String) {
        self.clipboard.copy(text);
    }

    fn copy_picture(&self, address: &str) -> Wait<bool> {
        let (clipboard, resources) = (self.clipboard.clone(), self.resources.clone());
        let address = address.to_owned();
        Box::pin(async move {
            match resources.picture(&address).await {
                Ok(file) => clipboard.copy_picture(file.into()).await,
                Err(error) => {
                    tracing::warn!(%error, "a picture did not arrive");
                    false
                }
            }
        })
    }

    fn choose_files(&self) -> Wait<Vec<Outbound>> {
        let files = self.dialogs.files();
        Box::pin(async move {
            files
                .await
                .iter()
                .filter_map(|path| outbound(path))
                .collect()
        })
    }

    fn choose_file(&self, wanted: Wanted) -> Wait<Option<Outbound>> {
        let file = self.dialogs.file(wanted);
        Box::pin(async move { outbound(&file.await?) })
    }

    fn read(&self, file: &Outbound) -> Wait<Option<Vec<u8>>> {
        let file = file.clone();
        Box::pin(attachments::read(file))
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
        let place = self.dialogs.place(name);
        Box::pin(async move { place.await.map(Place::from) })
    }

    fn dropped_files(&self, event: &DragData) -> Vec<Outbound> {
        let files = event.files();
        files.iter().filter_map(|it| outbound(&it.path())).collect()
    }

    fn copied_files(&self) -> Wait<Vec<Outbound>> {
        let (clipboard, attachments) = (self.clipboard.clone(), self.attachments.clone());
        Box::pin(async move {
            match clipboard.copied().await {
                Copied::Nothing => Vec::new(),
                Copied::Files(files) => files.iter().filter_map(|path| outbound(path)).collect(),
                Copied::Picture(picture) => match attachments.pasted(picture).await {
                    Ok(file) => vec![file],
                    Err(error) => {
                        tracing::error!(%error, "a picture that was pasted cannot be kept");
                        Vec::new()
                    }
                },
            }
        })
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
        1.0
    }

    #[cfg(feature = "stage")]
    fn is_touched(&self) -> bool {
        crate::stage::phone().is_some()
    }

    #[cfg(feature = "stage")]
    fn screen(&self) -> Option<(f64, f64)> {
        crate::stage::phone().map(|(width, height)| (width.into(), height.into()))
    }

    fn hold_list(&self, _list: &MountedData) -> Option<Rc<dyn Any>> {
        None
    }

    fn pixels(&self, element: &MountedData) -> f64 {
        fields::pixels(element)
    }

    fn set_full_screen(&self, is_full: bool) {
        if let Some(window) = self.window() {
            // A window that was full by itself stays as it is until somebody ends that here.
            window.set_fullscreen(is_full.then_some(Fullscreen::Borderless(None)));
            // A window can already be as large as the screen: then nothing else says it.
            self.system
                .set_shape(match (is_full, window.is_maximized()) {
                    (true, _) => WindowShape::Full,
                    (false, true) => WindowShape::Maximized,
                    (false, false) => WindowShape::Free,
                });
        }
    }

    fn set_colors(&self, is_light: bool) {
        if let Some(window) = self.window() {
            paint_title_bar(&*window, is_light);
        }
    }

    fn has_attention(&self) -> bool {
        self.system.has_attention()
    }

    fn show_waiting(&self, count: u32) {
        self.system.show_waiting(self, count);
    }

    fn set_language(&self, language: Language) {
        self.system.speak(self, Catalog::load(language));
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
        self.system.notices()
    }

    fn notify(&self, notice: Notice) {
        self.system.notify(notice);
    }

    /// Nobody has to be asked: whoever wants none says so in the settings of the system.
    fn ask_for_notices(&self) -> Wait<Notices> {
        Box::pin(std::future::ready(self.notices()))
    }

    /// The system keeps them until somebody clears them away, as with every other app.
    fn withdraw(&self, _which: Which) {}

    /// The app stays there when its window is closed.
    fn push(&self) -> Option<Rc<dyn Push>> {
        None
    }

    fn machine(&self) -> Wait<Option<Machine>> {
        Box::pin(std::future::ready(None))
    }

    fn autostart(&self) -> Wait<Option<Autostart>> {
        Box::pin(self.system.autostart())
    }

    fn set_autostart(&self, autostart: Autostart) -> Wait<Option<Autostart>> {
        Box::pin(self.system.set_autostart(autostart))
    }

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    fn update_way(&self) -> Option<UpdateWay> {
        self.updater.way()
    }

    fn updates(&self) -> watch::Receiver<UpdateState> {
        self.updater.state()
    }

    fn update_trouble(&self) -> Option<String> {
        self.updater.trouble()
    }

    fn check_for_update(&self) {
        self.updater.look();
    }

    fn waits_for_update(&self) -> watch::Receiver<bool> {
        self.updater.waits()
    }

    fn open_without_update(&self) {
        self.updater.go_on();
    }

    fn install_update(&self) {
        self.updater.install();
    }

    fn window(&self) -> watch::Receiver<WindowState> {
        self.system.view()
    }

    fn title_bar(&self) -> Option<TitleBar> {
        let own = if self.is_mac() {
            TitleBar::AroundButtons
        } else {
            TitleBar::Whole
        };
        #[cfg(feature = "stage")]
        return crate::stage::title_bar(own);
        #[cfg(not(feature = "stage"))]
        Some(own)
    }

    fn order_window(&self, order: WindowOrder) {
        let Some(window) = self.window() else {
            return;
        };
        match order {
            WindowOrder::Move => match window.drag_window() {
                Ok(()) => self.grip.take(),
                Err(error) => tracing::warn!(%error, "the window stays where it is"),
            },
            WindowOrder::Menu => window.show_window_menu(self.grip.mouse().into()),
            WindowOrder::Minimize => window.set_minimized(true),
            WindowOrder::Maximize => window.set_maximized(!window.is_maximized()),
            WindowOrder::Close => self.system.order(Order::Hide),
        }
    }

    fn global_keys(&self) -> watch::Receiver<GlobalKeys> {
        self.system.keys.state()
    }

    fn follow_keys(&self, keys: &[Keybind]) {
        self.system.keys.follow(keys);
    }

    fn next_key(&self) -> Wait<KeyPress> {
        Box::pin(self.system.keys.next())
    }

    fn allow_keys(&self) {
        self.system.keys.allow();
    }
}

/// Windows leaves a line of its own bar above that of the app, in these colours. Before
/// Windows 11 nothing happens.
#[cfg(windows)]
fn paint_title_bar(window: &dyn Window, is_light: bool) {
    use dioxus_native::winit::platform::windows::{Color, WindowExtWindows as _};

    let (bar, text) = if is_light {
        (
            Color::from_rgb(0xd4, 0xd4, 0xe2),
            Color::from_rgb(0x2c, 0x2b, 0x39),
        )
    } else {
        (
            Color::from_rgb(0x0b, 0x0b, 0x10),
            Color::from_rgb(0xd8, 0xd8, 0xde),
        )
    };
    window.set_title_background_color(Some(bar));
    window.set_title_text_color(text);
}

/// Elsewhere the bar belongs to the system.
#[cfg(not(windows))]
const fn paint_title_bar(_window: &dyn Window, _is_light: bool) {}

/// Shows a page in the browser. Nothing but pages and mail is ever opened: a message must
/// not be able to start a program.
pub(crate) fn open_link(address: &str) {
    let is_page = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme));
    if !is_page {
        tracing::warn!("not a page, and not opened");
        return;
    }
    let address = address.to_owned();
    tokio::task::spawn_blocking(move || {
        if let Err(error) = webbrowser::open(&address) {
            tracing::error!(%error, "no browser opened");
        }
    });
}
