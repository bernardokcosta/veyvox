//! From an empty window to somebody who is signed in.

use std::{rc::Rc, time::Duration};

use dioxus::prelude::*;
use tokio::sync::mpsc::unbounded_channel;
use veyvox_client::{
    Origin, Token,
    api::Api,
    link::Speaker,
    session::{Session, Update},
    time::sleep,
    world::World,
};
use veyvox_domain::ids::UserId;

use crate::{
    account::{Account, Known, Line, use_api, use_view},
    activity::{MusicHint, use_activities, use_activities_provider},
    address::{Address, use_address, use_place_in_address},
    alerts::{
        Alert, Opened, Pressed, Scene, use_opened, use_pressed, use_question_about_notices,
        use_withdrawal,
    },
    bar::{Bar, use_caption, use_top_provider},
    calls::{
        FloatingCall, Heard, IncomingCall, use_call_keys, use_call_keys_provider, use_camera_pause,
        use_look_of_call, use_look_provider, use_phone, use_phone_provider, use_shown_call,
    },
    clock::use_clock,
    desk::{Desk, Wish},
    films::use_theater_provider,
    frame::{Frame, Skeleton, use_edges_provider, use_guard},
    games::{is_about_games, use_arcade, use_arcade_provider},
    host::{Host, now_ms, use_host},
    layers::{Corner, LayerStack, Layers, MenuLayer, Menus, use_text_menu},
    layout::use_layout_provider,
    measure,
    outbox::{use_kept_outbox, use_left},
    own::use_own_provider,
    pages::use_library_provider,
    parts::{BubbleLayer, Bubbles, Tip, TitleLayer, Titles, ToastLayer, Toasts, TooltipLayer},
    people::{PeopleLayer, use_people_provider},
    pick::use_gif_search,
    pocket::{Pocket, Shell, use_depth, use_pocket_provider},
    push::{self, use_notifying_provider},
    recovery::{Facts, RecoveryCard, Remedy, Trouble},
    screens::{Admittance, ChooseServer, Entrance, TooDifferent},
    settings::{self, Scale, Settings, use_settings},
    soundboard::{is_about_sounds, use_board, use_board_provider},
    system::{Call, Goal, RELEASES, Tastes},
    talk::{InHand, Poke, Pokes, use_handed, use_kept_drafts, use_positions_provider},
    terms::Agreement,
    texts::{Texts, use_texts},
    transfers::use_kept_transfers,
    troubles::use_troubles,
    updates::{UpdateNotice, use_updates_provider},
    upgrade::{Opening, Phase, UpgradePrompt, upgrade, use_opening},
    viewers::use_viewers_provider,
    watched::use_watched,
    windows::{WindowLayer, Windows},
};

/// How far somebody is.
#[derive(Clone)]
pub(crate) enum Stage {
    /// Looking whether they are signed in.
    Starting,
    /// No server is known. Whoever only wants another one can go back to the one they had.
    ChooseServer { instead_of: Option<Api> },
    /// Nobody is signed in there.
    SignedOut(Api),
    /// Somebody is.
    Inside(Api, Token),
}

/// Goes from one stage to the next.
pub(crate) fn use_stage() -> Signal<Stage> {
    use_context()
}

/// So many pixels of the page are always there, however large everything is: what the web
/// client needs to look as it does on a computer.
const LEAST_WIDTH: f32 = 768.0;

/// The connection of whoever is signed in, for what happens outside of the window.
#[derive(Clone, Copy)]
struct OpenLine(Signal<Option<Speaker>>);

/// Whether the colours are dark on light.
#[derive(Clone, Copy)]
struct IsLight(Memo<bool>);

pub(crate) fn use_is_light() -> Memo<bool> {
    use_context::<IsLight>().0
}

/// What somebody wants less of.
#[derive(Clone, Copy)]
struct Tasted(Signal<Tastes>);

pub(crate) fn use_tastes() -> ReadSignal<Tastes> {
    use_context::<Tasted>().0.into()
}

/// Everything. Needs an [`Rc<dyn Host>`](Host) as context.
#[component]
pub fn App() -> Element {
    let host = use_host();
    let settings = use_context_provider(|| Signal::new(Settings::load(&*host)));
    let mut stage = use_context_provider(|| Signal::new(Stage::Starting));
    let mut opened = use_context_provider(|| Opened(Signal::new(None))).0;
    let mut pressed = use_context_provider(|| Pressed(Signal::new(Vec::new()))).0;
    let mut handed = use_context_provider(|| InHand(Signal::new(None))).0;
    let address = use_context_provider(|| Address::new(&host));
    let speaker = use_context_provider(|| OpenLine(Signal::new(None))).0;
    let mut catalog = use_signal(|| host.first_catalog());
    let texts = use_context_provider(|| Texts(catalog));
    use_context_provider(|| Signal::new(None::<Tip>));
    use_context_provider(Toasts::new);
    use_context_provider(Agreement::new);
    use_context_provider(BubbleLayer::new);
    let layers = use_context_provider(Layers::new);
    let top = use_top_provider();
    use_context_provider(Menus::new);
    let hotkeys = use_context_provider(|| Hotkeys(CopyValue::new(None)));
    let look = use_look_provider();
    let call_keys = use_call_keys_provider(settings);
    let titles = use_context_provider(|| Titles::new(Rc::clone(&host)));
    let layout = use_layout_provider(settings, layers);
    let deep = use_context_provider(|| Deep(CopyValue::new(None)));
    use_clock(texts);
    let mut is_system_light = use_signal(|| host.is_light());
    let is_light = use_memo(move || settings.read().is_light(is_system_light()));
    use_context_provider(|| IsLight(is_light));
    let mut tastes = use_context_provider(|| Tasted(Signal::new(host.tastes()))).0;
    let mut page = use_scale(settings, layers);
    use_layers_of_one_stage(stage, layers);

    let settings_host = Rc::clone(&host);
    use_effect(move || {
        let language = settings.read().language(&*settings_host);
        settings_host.set_language(language);
        if catalog.peek().language() == language {
            return;
        }
        let host = Rc::clone(&settings_host);
        spawn(async move {
            let other = host.catalog(language).await;
            // Somebody may have chosen another one while it came.
            if let Some(other) = other
                && settings.peek().language(&*host) == language
            {
                catalog.set(other);
            }
        });
    });
    let colors_host = Rc::clone(&host);
    use_effect(move || colors_host.set_colors(is_light()));
    let keybinds = use_memo(move || settings.read().keybinds.clone());
    let keys_host = Rc::clone(&host);
    use_effect(move || keys_host.follow_keys(&keybinds.read()));
    let calls_host = Rc::clone(&host);
    // Somebody wants another server before it is known which one they have.
    let mut wants_choice = use_signal(|| false);
    let opening = use_opening();
    use_future(move || {
        let host = Rc::clone(&calls_host);
        async move {
            loop {
                match host.next_call().await {
                    Call::Looks => {
                        is_system_light.set(host.is_light());
                        tastes.set(host.tastes());
                    }
                    Call::ChooseServer if matches!(*stage.peek(), Stage::Starting) => {
                        wants_choice.set(true);
                    }
                    Call::ChooseServer => choose_server(stage),
                    Call::Open(Goal::Update) => upgrade(&*host),
                    Call::Open(goal) => opened.set(Some(goal)),
                    Call::Pressed(press) => pressed.write().push(press),
                    Call::Handed(next) => handed.set(Some(next)),
                    Call::Went(path) => address.went(&path),
                    Call::Touch => layout.look(&*host),
                    Call::Back => {
                        if !layers.escape()
                            && !look.escape()
                            && let Some(back) = *deep.0.peek()
                        {
                            back.call(());
                        }
                    }
                    Call::Check { network_changed } => {
                        if let Some(speaker) = &*speaker.peek() {
                            speaker.check(network_changed);
                        }
                    }
                }
            }
        }
    });
    let start_host = Rc::clone(&host);
    use_future(move || {
        let host = Rc::clone(&start_host);
        async move {
            let chosen = settings.peek().clone();
            stage.set(first_stage(&*host, &chosen).await);
            if *wants_choice.peek() {
                choose_server(stage);
            }
        }
    });

    let writer = Rc::clone(&host);
    let zoom_host = Rc::clone(&host);
    let language = catalog.read().language();
    let theme = if is_light() { "light" } else { "dark" };
    let covered = layout.covered(layers.size().height);
    let text_menu = use_text_menu();
    rsx! {
        div {
            id: "root",
            class: "font-sans text-txt-primary outline-none",
            // So that keys arrive here when no field has the focus.
            tabindex: "-1",
            onmounted: move |event| {
                layers.set_page(event.data());
                titles.set_page(event.data());
                page.set(Some(event.data()));
            },
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    layers.set_size(size);
                }
            },
            onmousemove: move |event| {
                // A browser says this for a tap too.
                if !layout.is_touched() {
                    let point = measure::point(&event);
                    titles.follow(Corner::new(point.x, point.y));
                }
            },
            onmousedown: move |event| {
                layers.press_outside();
                call_keys.click(event.trigger_button());
            },
            onmouseup: move |event| call_keys.unclick(event.trigger_button()),
            oncontextmenu: move |event| text_menu.open(&event),
            onkeyup: move |event| call_keys.release(&event),
            onkeydown: move |event| {
                let is_writing = page.peek().as_ref().is_none_or(|page| writer.is_writing(page));
                call_keys.press(&event, is_writing);
                titles.hide();
                let scale = settings.peek().scale;
                if let Some(next) = scale_key(&event, scale) {
                    event.prevent_default();
                    settings::change(&*zoom_host, settings, |settings| settings.scale = next);
                }
                if event.key() == Key::Named(NamedKey::Escape)
                    && (layers.escape() || look.escape())
                {
                    event.prevent_default();
                    return;
                }
                let press = *hotkeys.0.peek();
                if let Some(press) = press.filter(|_| !is_writing && !layers.is_covered())
                    && press.call(event.clone())
                {
                    event.prevent_default();
                }
            },
            lang: language.code(),
            dir: if language.is_rtl() { "rtl" } else { "ltr" },
            "data-theme": theme,
            "data-motion": tastes().less_motion.then_some("less"),
            "data-glass": tastes().less_glass.then_some("less"),
            "data-viewport": layout.viewport(),
            "data-touch": layout.is_touched().then_some(""),
            style: "--interface-scale:1;--titlebar-inset:{top.height()}px;--keyboard:{covered}px;position:fixed;inset:0;padding-top:var(--titlebar-inset);overflow:hidden",
            // Nothing is begun that the new version would end.
            if opening() == Some(Phase::Busy) {
                Opening {}
            } else {
            match stage.read().clone() {
                // It draws the layers itself: what is in them knows the account.
                Stage::Inside(api, token) => rsx! {
                    Inside { api, token }
                },
                Stage::Starting => rsx! {
                    div { class: "h-full bg-surface-base" }
                },
                Stage::ChooseServer { instead_of } => rsx! {
                    ChooseServer { instead_of }
                    MenuLayer {}
                    LayerStack {}
                },
                Stage::SignedOut(api) => rsx! {
                    Entrance { api }
                    MenuLayer {}
                    LayerStack {}
                },
            }
            }
            if opening() == Some(Phase::Looking) {
                Opening {}
            }
            Bar {}
            if opening().is_none() {
                UpgradePrompt {}
            }
            Bubbles {}
            TooltipLayer {}
            TitleLayer {}
            ToastLayer {}
        }
    }
}

/// What going back does when nothing floats over the page.
#[derive(Clone, Copy)]
struct Deep(CopyValue<Option<Callback<()>>>);

/// Goes back through the screens of a phone, for as long as somebody is signed in.
fn use_going_back(pocket: Pocket) {
    let mut deep = use_context::<Deep>();
    let back = use_callback(move |()| {
        pocket.back();
    });
    use_hook(|| deep.0.set(Some(back)));
    use_drop(move || deep.0.set(None));
}

/// What floated over a stage goes with it.
///
/// The next stage is there before the last one is gone. It would draw the layers of that
/// once more, without the account that is around them there.
fn use_layers_of_one_stage(stage: Signal<Stage>, layers: Layers) {
    let now = std::mem::discriminant(&*stage.read());
    let mut last = use_hook(|| CopyValue::new(now));
    if *last.peek() != now {
        last.set(now);
        layers.clear();
    }
}

/// What the keys of the account do while nobody writes and no window covers the page. Says
/// whether it did something.
#[derive(Clone, Copy)]
struct Hotkeys(CopyValue<Option<Callback<KeyboardEvent, bool>>>);

/// Hears keys for as long as somebody is signed in.
fn use_hotkeys(press: impl FnMut(KeyboardEvent) -> bool + 'static) {
    let mut hotkeys = use_context::<Hotkeys>();
    let press = use_callback(press);
    use_hook(|| hotkeys.0.set(Some(press)));
    use_drop(move || hotkeys.0.set(None));
}

/// Shows on the icon of the app how much waits, for as long as somebody is signed in.
fn use_waiting() {
    let host = use_host();
    let waiting = use_view(World::waiting).unwrap_or_default();
    let shown = Rc::clone(&host);
    use_effect(use_reactive!(|waiting| shown.show_waiting(waiting)));
    use_drop(move || host.show_waiting(0));
}

/// Lets somebody choose another server, and go back to the one they have.
pub(crate) fn choose_server(mut stage: Signal<Stage>) {
    let instead_of = match &*stage.peek() {
        Stage::Inside(api, _) | Stage::SignedOut(api) => Some(api.clone()),
        Stage::Starting | Stage::ChooseServer { .. } => return,
    };
    stage.set(Stage::ChooseServer { instead_of });
}

/// Keeps everything as large as it is chosen, also when the window changes. What this answers
/// has to be told the page.
fn use_scale(settings: Signal<Settings>, layers: Layers) -> Signal<Option<Rc<MountedData>>> {
    let host = use_host();
    let page = use_signal(|| None::<Rc<MountedData>>);
    let scale = use_memo(move || settings.read().scale);
    use_effect(move || {
        layers.size();
        if let Some(page) = &*page.read() {
            measure::set_ratio(host.set_scale(page, scale().factor(), LEAST_WIDTH));
        }
    });
    page
}

/// The size that some keys ask for: those that every browser has.
fn scale_key(event: &KeyboardEvent, scale: Scale) -> Option<Scale> {
    let modifiers = event.modifiers();
    if !(modifiers.ctrl() || modifiers.meta()) || modifiers.alt() {
        return None;
    }
    match event.key() {
        Key::Character(key) => next_scale(&key, scale),
        Key::Named(_) => None,
    }
}

fn next_scale(key: &str, scale: Scale) -> Option<Scale> {
    match key {
        "+" | "=" => Some(scale.larger()),
        "-" => Some(scale.smaller()),
        "0" => Some(Scale::default()),
        _ => None,
    }
}

async fn first_stage(host: &dyn Host, settings: &Settings) -> Stage {
    let chosen = || settings.server.as_deref()?.parse::<Origin>().ok();
    let Some(origin) = host.only_server().or_else(chosen) else {
        return Stage::ChooseServer { instead_of: None };
    };
    host.show_pictures_of(&origin);
    let token = host.token(&origin).await;
    let api = settings.server(Api::new(host.http(), origin));
    match token {
        Some(token) => Stage::Inside(api, token),
        None => Stage::SignedOut(api),
    }
}

/// Keeps the connection and what is known through it.
#[component]
fn Inside(api: ReadSignal<Api>, token: ReadSignal<Token>) -> Element {
    let host = use_host();
    let mut stage = use_stage();
    let mut known: Known = use_context_provider(|| Signal::new(None::<World>));
    let mut account: Account = use_context_provider(|| Signal::new(None::<Api>));
    let mut line = use_context_provider(|| Signal::new(Line::Down));
    let address = use_address();
    let place = use_context_provider(|| Signal::new(address.place()));
    let settings = use_settings();
    let texts = use_texts();
    let mut desk = use_context_provider(|| Desk::new(known, account));
    let phone = use_phone_provider(use_context(), known, desk);
    use_look_of_call();
    use_troubles(&phone, api, known);
    let board = use_board_provider(&phone, desk);
    use_library_provider();
    let arcade = use_arcade_provider(&phone, known, desk);
    let pokes = use_context_provider(Pokes::new);
    use_hotkeys(move |event| board.press(&event));
    let mut open_line = use_context::<OpenLine>().0;
    use_drop(move || open_line.set(None));

    use_future(move || {
        let host = Rc::clone(&host);
        async move {
            let api = api.peek().clone();
            let mut begin = |token| {
                let session = Session::start(host.http(), &api, token);
                account.set(Some(session.api().clone()));
                desk.speaker.set(Some(session.speaker()));
                open_line.set(Some(session.speaker()));
                session
            };
            let mut session = begin(token.peek().clone());
            // When everything was there for the first time.
            let mut since_ms = None;
            let (wishes, mut wished) = unbounded_channel();
            desk.wishes.set(Some(wishes));
            loop {
                let update = tokio::select! {
                    update = session.next() => update,
                    Some(wish) = wished.recv() => {
                        match wish {
                            Wish::Ask(needs) => session.ask(needs),
                            Wish::Renew(token) => {
                                host.keep_token(api.origin(), Some(token.clone()));
                                session = begin(token);
                            }
                            Wish::SignOut => break,
                        }
                        continue;
                    }
                };
                let Some(update) = update else {
                    break;
                };
                let heard = match &update {
                    Update::Event(event) => Heard::of(event),
                    _ => None,
                };
                let about_sounds = match &update {
                    Update::Event(event) if is_about_sounds(event) => Some((**event).clone()),
                    _ => None,
                };
                let about_games = match &update {
                    Update::Event(event) if is_about_games(event) => Some((**event).clone()),
                    _ => None,
                };
                match update {
                    Update::Online(is_online) => {
                        line.set(if is_online { Line::Up } else { Line::Down });
                        // The call learns of a connection once it is known whose it is.
                        if !is_online {
                            phone.went_offline();
                        }
                    }
                    Update::Incompatible => line.set(Line::TooDifferent),
                    Update::Nothing => {}
                    update => {
                        let now_ms = now_ms();
                        let alert = known.peek().as_ref().and_then(|world| {
                            let scene = Scene {
                                has_attention: host.has_attention(),
                                open: place.peek().conversation(),
                                since_ms,
                                now_ms,
                            };
                            Alert::of(&update, world, scene, &settings.peek(), texts)
                        });
                        let poke = known.peek().as_ref().and_then(|world| match &update {
                            Update::Event(event) => Poke::of(event, world, now_ms),
                            _ => None,
                        });
                        let needs = update.apply(&mut known.write(), now_ms);
                        if known.peek().is_some() {
                            since_ms.get_or_insert(now_ms);
                        }
                        if let Some(poke) = poke {
                            pokes.show(poke);
                        }
                        if let Some(alert) = alert {
                            alert.raise(&*host, &phone);
                        }
                        session.ask(needs);
                    }
                }
                if let Some(heard) = heard {
                    phone.told(heard);
                }
                if let Some(event) = about_sounds {
                    board.told(event);
                }
                if let Some(event) = about_games {
                    arcade.told(&event);
                }
            }
            host.keep_token(api.origin(), None);
            // Notifications are for whoever is signed in.
            push::leave(&host, account.peek().clone());
            host.withdraw(Rc::new(|_| true));
            address.leave();
            stage.set(Stage::SignedOut(api));
        }
    });

    if line() == Line::TooDifferent {
        return rsx! {
            TooDifferent { api: api() }
        };
    }
    let Some(me) = use_view(|world| world.me().id) else {
        return rsx! {
            Waiting {}
        };
    };
    rsx! {
        Admittance { api,
            SignedIn { api, me }
        }
    }
}

/// How long a server may take to answer before somebody is offered more than to wait.
const PATIENCE: Duration = Duration::from_secs(10);

/// Until the server said who this is. If it does not answer at all, there is something to do
/// about it, and it goes on by itself as soon as it does.
#[component]
fn Waiting() -> Element {
    let host = use_host();
    let line: Signal<Line> = use_context();
    let desk: Desk = use_context();
    let stage = use_stage();
    let mut is_late = use_signal(|| false);
    use_future(move || async move {
        sleep(PATIENCE).await;
        is_late.set(true);
    });
    let updates = Rc::clone(&host);
    let state = use_watched(|| updates.updates());
    // Without another server to go to and without an app to renew, there is only to wait.
    let is_page = host.only_server().is_some();
    if !is_late() || is_page || line() == Line::Up {
        return rsx! {
            Skeleton {}
        };
    }
    let facts = Facts {
        trouble: Trouble::NoServer,
        detail: "no answer".to_owned(),
        version: host.version(),
        way: host.update_way(),
    };
    rsx! {
        RecoveryCard {
            facts,
            state: state(),
            update_trouble: host.update_trouble(),
            onhelp: move |remedy| match remedy {
                Remedy::Reload => {
                    if let Some(speaker) = &*desk.speaker.peek() {
                        speaker.check(true);
                    }
                }
                Remedy::Install => host.install_update(),
                Remedy::Check => host.check_for_update(),
                Remedy::ChangeServer => choose_server(stage),
                Remedy::OpenReleases => host.open_link(RELEASES),
                Remedy::Copy(text) => host.copy(text),
                // The window is not here only for this.
                Remedy::Quit => {}
            },
        }
    }
}

/// Everything there is once the server said who this is.
#[component]
fn SignedIn(api: ReadSignal<Api>, me: UserId) -> Element {
    let own = use_own_provider(api.peek().origin(), me);
    let phone = use_phone();
    let board = use_board();
    let arcade = use_arcade();
    use_hook(move || {
        phone.restore(own.clone());
        board.restore(own.clone());
        arcade.restore(own);
    });
    use_gif_search();
    let drafts = use_kept_drafts();
    let left = use_left();
    let transfers = use_kept_transfers(|| &drafts.files() | &left.files());
    use_kept_outbox(left, &transfers);
    use_context_provider(Windows::new);
    use_caption();
    use_call_keys();
    use_visibility();
    use_effort();
    use_limits();
    use_updates_provider();
    use_activities_provider();
    use_games_beside_calls();
    use_opened();
    use_pressed();
    use_handed();
    use_shown_call();
    use_camera_pause();
    use_notifying_provider();
    use_question_about_notices();
    use_withdrawal();
    use_place_in_address();
    use_waiting();
    use_people_provider();
    use_viewers_provider();
    use_theater_provider();
    use_edges_provider();
    use_positions_provider();
    use_guard();
    let pocket = use_pocket_provider();
    use_going_back(pocket);
    use_depth();
    rsx! {
        if pocket.is_used() {
            Shell {}
        } else {
            Frame {}
            FloatingCall {}
        }
        UpdateNotice {}
        MusicHint {}
        WindowLayer {}
        PeopleLayer {}
        IncomingCall {}
        MenuLayer {}
        LayerStack {}
    }
}

/// Shows calls only as far as somebody can see them.
fn use_visibility() {
    let host = use_host();
    let phone = use_phone();
    let window = use_watched(|| host.window());
    let is_visible = use_memo(move || window.read().is_visible);
    use_effect(move || {
        let is_visible = is_visible();
        phone.act(|session, now| {
            session.set_visible(is_visible, now);
            if !is_visible {
                session.stop_testing_camera(now);
            }
        });
    });
}

/// Asks for less in calls while the device cannot do everything.
fn use_effort() {
    let host = use_host();
    let phone = use_phone();
    let effort = use_watched(|| host.effort());
    use_effect(move || {
        let effort = effort();
        phone.act(|session, now| session.set_effort(effort, now));
    });
}

/// Lets calls know that a game runs, which needs the same computer as a shared screen.
fn use_games_beside_calls() {
    let phone = use_phone();
    let activities = use_activities();
    let is_playing = use_memo(move || !activities.running().is_empty());
    use_effect(move || {
        let is_playing = is_playing();
        phone.act(|session, _| session.set_beside_game(is_playing));
    });
}

/// Asks what the server allows to send in calls, at the start of every session.
fn use_limits() {
    let api = use_api();
    let phone = use_phone();
    let session = use_view(World::began_ms);
    let _limits = use_resource(use_reactive!(|session| {
        let api = api.peek().clone();
        async move {
            if session.is_some()
                && let Some(api) = api
                && let Ok(limits) = api.streaming_limits().await
            {
                phone.set_limits(limits);
            }
        }
    }));
}

/// Remembers the server and goes on to it.
pub(crate) fn enter_server(host: &dyn Host, mut settings: Signal<Settings>, api: &Api) {
    host.show_pictures_of(api.origin());
    settings.write().server = Some(api.origin().to_string());
    settings.peek().save(host);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_browsers_change_the_size_of_everything() {
        let usual = Scale::default();
        assert_eq!(next_scale("+", usual), Some(usual.larger()));
        assert_eq!(next_scale("=", usual), Some(usual.larger()));
        assert_eq!(next_scale("-", usual), Some(usual.smaller()));
        assert_eq!(next_scale("0", usual.larger()), Some(usual));
        assert_eq!(next_scale("1", usual), None);
    }
}
