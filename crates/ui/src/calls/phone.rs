//! The call of this client: the rules of `veyvox-call`, with everything they need to happen.
//!
//! Screens read the [`Session`] through [`use_call`] and change it through [`Phone`], which
//! does what follows: it tells the server, the engine and the person.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use dioxus::prelude::*;
use tokio::sync::Notify;
use veyvox_call::{
    engine::{
        Clip, Cue, Devices, Drawn, EngineNews, EngineOrder, Place, Playing, Problem, Question,
        Report, Shareable, View,
    },
    inspection::{Inspection, Inspector, Recording},
    session::{Action, Choice, Connection, Notice, Room, Session, Surroundings},
    settings::CallSettings,
};
use veyvox_client::time::sleep;
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{Status, admin::StreamingLimits};

use super::{
    around::{Heard, surroundings},
    away::{Doing, LOOK_EVERY, Quiet},
    choices::Choices,
    cues::{Ears, Moment, effect_volume},
    engine::{Engine, EngineCall},
    notices::words,
    plugged::{Plugged, forget_what_is_gone},
};
use crate::{
    account::Known,
    adoption,
    desk::Desk,
    host::{Host, use_host},
    own::Own,
    parts::{Toasts, Tone},
    system::Allowed,
    texts::Texts,
};

/// What is kept for this account.
const SETTINGS: &str = "calls";
const CHOICES: &str = "call-view";

/// The sounds that go on until somebody answers, by the number they are played under.
const RINGING_HERE: u32 = 1;
const RINGING_THERE: u32 = 2;
/// The first number of a sound that is played once.
const FIRST_SOUND: u32 = 100;
/// Nothing is ever due later than this, so that a clock that jumped does not matter.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// How loud the microphone is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Level {
    /// In dBFS.
    pub(crate) decibels: f32,
    pub(crate) is_voice: bool,
}

/// A sound that is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Played {
    pub(crate) id: u32,
    pub(crate) was_heard: bool,
}

/// The call of this client.
#[derive(Clone, Copy)]
pub(crate) struct Phone {
    session: Signal<Session>,
    choices: Signal<Choices>,
    devices: Signal<Devices>,
    shareables: Signal<Option<Vec<Shareable>>>,
    level: Signal<Option<Level>>,
    places: Signal<BTreeMap<View, Place>>,
    /// How large the pictures are by themselves, where the engine makes them fit.
    wholes: Signal<BTreeMap<View, (u32, u32)>>,
    played: Signal<Option<Played>>,
    inspection: Signal<Option<Inspection>>,
    recording: Signal<Option<Recording>>,
    recorded: Signal<Option<String>>,
    known: Known,
    desk: Desk,
    toasts: Toasts,
    texts: Texts,
    open_settings: Callback<()>,
    within: CopyValue<Within>,
}

/// What no screen shows.
struct Within {
    engine: Rc<dyn Engine>,
    host: Rc<dyn Host>,
    /// Something happened that can bring the next timer forward.
    changed: Rc<Notify>,
    own: Option<Own>,
    around: Surroundings,
    actions: VecDeque<Action>,
    /// Whether the actions are being done, further up.
    is_acting: bool,
    ears: Ears,
    quiet: Quiet,
    looks_at: Duration,
    rings: [Option<ConversationId>; 2],
    next_sound: u32,
    /// Every place where pictures are drawn, by its number.
    drawn: HashMap<u32, Drawn>,
    next_drawn: u32,
    is_measuring: bool,
    /// How many want to know how the connections do.
    inspecting: u32,
    inspector: Inspector,
    /// Whether the engine was asked for the devices, and keeps saying them.
    knows_devices: bool,
    plugged: Plugged,
}

impl PartialEq for Phone {
    fn eq(&self, other: &Self) -> bool {
        self.session == other.session
    }
}

/// Makes the call for everything below.
pub(crate) fn use_phone_provider(engine: Rc<dyn Engine>, known: Known, desk: Desk) -> Phone {
    let host = use_host();
    let opener = Rc::clone(&host);
    let open_settings = use_callback(move |()| opener.open_settings());
    let phone = use_context_provider(|| Phone::new(engine, host, open_settings, known, desk));
    use_future(move || phone.listen());
    use_future(move || phone.keep_time());
    use_effect(move || {
        let _ = known.read();
        phone.look_around();
    });
    use_drop(move || phone.hang_up());
    phone
}

pub(crate) fn use_phone() -> Phone {
    use_context()
}

/// The part of the call that a component shows. It is drawn again only when that part
/// changes.
pub(crate) fn use_call<T: Clone + PartialEq + 'static>(
    mut view: impl FnMut(&Session) -> T + 'static,
) -> T {
    let phone = use_phone();
    use_memo(move || view(&phone.session.read())).cloned()
}

/// How the connections of the call do, looked at for as long as the component is there.
/// `None` until the first numbers arrive.
pub(crate) fn use_inspection() -> Signal<Option<Inspection>> {
    let phone = use_phone();
    use_hook(|| phone.inspect(true));
    use_drop(move || phone.inspect(false));
    phone.inspection
}

impl Phone {
    fn new(
        engine: Rc<dyn Engine>,
        host: Rc<dyn Host>,
        open_settings: Callback<()>,
        known: Known,
        desk: Desk,
    ) -> Self {
        Self {
            session: Signal::new(Session::new(CallSettings::default())),
            choices: Signal::new(Choices::default()),
            devices: Signal::new(Devices::default()),
            shareables: Signal::new(None),
            level: Signal::new(None),
            places: Signal::new(BTreeMap::new()),
            wholes: Signal::new(BTreeMap::new()),
            played: Signal::new(None),
            inspection: Signal::new(None),
            recording: Signal::new(None),
            recorded: Signal::new(None),
            known,
            desk,
            toasts: consume_context(),
            texts: consume_context(),
            open_settings,
            within: CopyValue::new(Within {
                engine,
                host,
                changed: Rc::default(),
                own: None,
                around: Surroundings::default(),
                actions: VecDeque::new(),
                is_acting: false,
                ears: Ears::default(),
                quiet: Quiet::default(),
                looks_at: Duration::ZERO,
                rings: [None; 2],
                next_sound: FIRST_SOUND,
                drawn: HashMap::new(),
                next_drawn: 0,
                is_measuring: false,
                inspecting: 0,
                inspector: Inspector::default(),
                knows_devices: false,
                plugged: Plugged::default(),
            }),
        }
    }

    // --- What there is to see ---

    /// The call, for whoever draws it.
    pub(crate) const fn session(self) -> Signal<Session> {
        self.session
    }

    pub(crate) const fn choices(self) -> Signal<Choices> {
        self.choices
    }

    pub(crate) const fn devices(self) -> Signal<Devices> {
        self.devices
    }

    /// What can be shared, `None` until the engine said it.
    pub(crate) const fn shareables(self) -> Signal<Option<Vec<Shareable>>> {
        self.shareables
    }

    pub(crate) const fn level(self) -> Signal<Option<Level>> {
        self.level
    }

    /// The sound that was over last.
    pub(crate) const fn played(self) -> Signal<Option<Played>> {
        self.played
    }

    /// How large the pictures of somebody are, once there are any. That does not depend on how
    /// large they are drawn here: what is drawn depends on it.
    pub(crate) fn picture_size(self, view: View) -> Option<(u32, u32)> {
        let places = self.places.read();
        let place = places.get(&view)?;
        let whole = self.wholes.read().get(&view).copied();
        Some(whole.unwrap_or((place.width, place.height)))
    }

    // --- What somebody does ---

    /// Does something with the call, and what follows from it.
    pub(crate) fn act(mut self, act: impl FnOnce(&mut Session, Duration)) {
        let now = self.now();
        let actions = {
            let mut session = self.session.write();
            act(&mut session, now);
            std::iter::from_fn(|| session.next_action()).collect::<Vec<_>>()
        };
        self.within.write().actions.extend(actions);
        self.do_actions();
        self.listen_to_changes();
        self.within.peek().changed.notify_one();
    }

    /// Goes into the call of a voice channel, out of any other.
    pub(crate) fn join(self, id: ConversationId) {
        self.get_ready_for(Room {
            id,
            is_direct: false,
        });
        self.act(|session, now| session.join(id, now));
    }

    /// Goes into a direct call: one that rings here, or one that others are in.
    pub(crate) fn answer(self, id: ConversationId, with_camera: bool) {
        self.get_ready_for(Room {
            id,
            is_direct: true,
        });
        self.act(|session, now| session.answer(id, with_camera, now));
    }

    /// Whether a direct call can begin at this moment. `is_rung` says whether one rings here.
    pub(crate) fn can_call(self, id: ConversationId, is_rung: bool) -> bool {
        self.session.peek().can_call(id, is_rung)
    }

    /// Calls the others of a direct conversation.
    pub(crate) fn call(self, id: ConversationId, with_camera: bool) {
        self.get_ready_for(Room {
            id,
            is_direct: true,
        });
        self.act(|session, _| session.call(id, with_camera));
    }

    /// Changes how calls sound and look, and keeps it.
    pub(crate) fn set(self, change: impl FnOnce(&mut CallSettings)) {
        let mut settings = self.session.peek().settings().clone();
        change(&mut settings);
        if settings == *self.session.peek().settings() {
            return;
        }
        if let Some(own) = &self.within.peek().own {
            own.save(SETTINGS, &settings);
        }
        self.act(|session, now| session.set_settings(settings, now));
    }

    /// Changes what is around calls, and keeps it.
    pub(crate) fn choose(mut self, change: impl FnOnce(&mut Choices)) {
        let mut choices = self.choices.peek().clone();
        change(&mut choices);
        if choices == *self.choices.peek() {
            return;
        }
        if let Some(own) = &self.within.peek().own {
            own.save(CHOICES, &choices.to_keep());
        }
        self.choices.set(choices);
    }

    /// Goes on with what this account chose on this device.
    pub(crate) fn restore(mut self, own: Own) {
        let settings: CallSettings = own.load_or(SETTINGS, adoption::CALLS).unwrap_or_default();
        let choices: Choices = own
            .load_or(CHOICES, adoption::CALL_VIEW)
            .unwrap_or_default();
        let (is_muted, is_deafened) = (choices.is_muted, choices.is_deafened);
        self.choices.set(choices);
        self.within.write().own = Some(own);
        self.act(|session, now| {
            session.set_settings(settings, now);
            session.restore(is_muted, is_deafened, now);
        });
    }

    pub(crate) fn set_limits(self, limits: StreamingLimits) {
        self.act(|session, now| session.set_limits(limits, now));
    }

    // --- The engine ---

    pub(crate) fn order(self, order: EngineOrder) {
        self.within.peek().engine.order(order);
    }

    /// Asks which microphones, speakers and cameras there are, now and from now on.
    pub(crate) fn ask_for_devices(mut self) {
        self.within.write().knows_devices = true;
        self.order(EngineOrder::Question(Question::Devices));
    }

    /// Lets the browser ask the person whether the microphone may be used.
    pub(crate) fn ask_for_microphone(self) {
        self.order(EngineOrder::Question(Question::Microphone));
    }

    /// Asks what can be shared at the moment.
    pub(crate) fn ask_for_shareables(self) {
        self.order(EngineOrder::Question(Question::Shareables));
    }

    /// Whether [`level`](Self::level) is wanted.
    pub(crate) fn measure(mut self, is_wanted: bool) {
        self.within.write().is_measuring = is_wanted;
        if !is_wanted {
            self.level.set(None);
        }
        self.order(EngineOrder::Measure(is_wanted));
    }

    /// Looks at the connections of the call, for as long as anybody wants that.
    pub(crate) fn inspect(mut self, is_wanted: bool) {
        let (before, now) = {
            let mut within = self.within.write();
            let before = within.inspecting;
            within.inspecting = if is_wanted {
                before + 1
            } else {
                before.saturating_sub(1)
            };
            (before > 0, within.inspecting > 0)
        };
        if before != now {
            self.forget_inspection();
            self.order(EngineOrder::Inspect(now));
        }
    }

    fn forget_inspection(mut self) {
        self.within.write().inspector = Inspector::default();
        if self.inspection.peek().is_some() {
            self.inspection.set(None);
        }
    }

    /// Notes how the shares of the call do from now on, whatever is open.
    pub(crate) fn start_recording(mut self) {
        let is_in_call = self.session.peek().connection() != Connection::None;
        if self.recording.peek().is_some() || !is_in_call {
            return;
        }
        self.recorded.set(None);
        let now = jiff::Timestamp::now().to_string();
        self.recording.set(Some(Recording::new(now, self.now())));
        self.inspect(true);
    }

    /// What was noted can be copied from now on.
    pub(crate) fn stop_recording(mut self) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        self.inspect(false);
        if !recording.is_empty() {
            let program = concat!("Veyvox ", env!("CARGO_PKG_VERSION")).to_owned();
            let chosen = self.session.peek().settings().screen;
            self.recorded.set(Some(recording.to_json(chosen, &program)));
        }
    }

    /// How long something has been noted, if it is.
    pub(crate) fn recording_seconds(self) -> Option<u64> {
        self.recording.read().as_ref().map(Recording::seconds)
    }

    /// The last recording that is over.
    pub(crate) const fn recorded(self) -> Signal<Option<String>> {
        self.recorded
    }

    fn inspected(mut self, report: Report) {
        let now = self.now();
        if self.within.peek().inspecting == 0 {
            return;
        }
        let seen = self.within.write().inspector.read(report, now);
        let is_full = {
            let most = self.session.peek().most_framerate();
            let mut recording = self.recording;
            let is_recording = recording.peek().is_some();
            is_recording && {
                let mut recording = recording.write();
                recording.as_mut().is_some_and(|recording| {
                    recording.add(&seen, most, now);
                    recording.is_full()
                })
            }
        };
        self.inspection.set(Some(seen));
        if is_full {
            self.stop_recording();
        }
    }

    /// Takes noise out of the own voice, or not any more, and says so with a sound.
    pub(crate) fn filter_noise(self, is_on: bool) {
        if self.session.peek().settings().noise_suppression == is_on {
            return;
        }
        self.set(|settings| settings.noise_suppression = is_on);
        self.cue(if is_on { Cue::FilterOn } else { Cue::FilterOff });
    }

    /// Watches the share of somebody, or no longer. It is heard here at once; the others hear it
    /// from the server.
    pub(crate) fn watch_share(self, user: UserId, is_watched: bool) {
        self.act(|session, now| session.watch_share(user, is_watched, now));
        self.cue(if is_watched {
            Cue::StreamUserJoined
        } else {
            Cue::StreamUserLeft
        });
    }

    /// Plays a sound of the app once, as loud as somebody chose.
    pub(crate) fn cue(self, cue: Cue) {
        let volume = effect_volume(self.choices.peek().effects_volume);
        if volume > 0 {
            self.play(Clip::Cue(cue), volume);
        }
    }

    /// Plays something once and says under which number.
    pub(crate) fn play(mut self, clip: Clip, volume: u16) -> u32 {
        let id = {
            let mut within = self.within.write();
            let id = within.next_sound;
            within.next_sound = id.checked_add(1).unwrap_or(FIRST_SOUND);
            id
        };
        self.play_as(id, clip, volume, false);
        id
    }

    /// Makes a sound that plays louder or quieter.
    pub(crate) fn play_at(self, id: u32, volume: u16) {
        self.order(EngineOrder::PlayAt(id, volume));
    }

    pub(crate) fn hush(self, id: u32) {
        self.order(EngineOrder::Hush(id));
    }

    fn play_as(self, id: u32, clip: Clip, volume: u16, repeats: bool) {
        let device = self.session.peek().settings().speakers.clone();
        self.order(EngineOrder::Play(Playing {
            id,
            clip,
            volume,
            repeats,
            device,
        }));
    }

    // --- Pictures ---

    /// A new place where pictures are drawn.
    pub(crate) fn new_canvas(mut self) -> u32 {
        let mut within = self.within.write();
        within.next_drawn += 1;
        within.next_drawn
    }

    /// Says how large something is drawn in a place, or that nothing is any more. The server
    /// then sends the size that fits, and the engine makes no larger pictures.
    pub(crate) fn draw(mut self, canvas: u32, drawn: Option<Drawn>) {
        let all: Vec<Drawn> = {
            let mut within = self.within.write();
            let before = match drawn {
                Some(drawn) => within.drawn.insert(canvas, drawn),
                None => within.drawn.remove(&canvas),
            };
            if before == drawn {
                return;
            }
            largest(within.drawn.values().copied())
        };
        let others = all.iter().filter_map(|it| {
            let user = it.view.user_id?;
            Some(((user, it.view.source), it.longest))
        });
        let others = others.collect();
        self.order(EngineOrder::Draw(all));
        self.act(|session, now| session.set_drawn(others, now));
    }

    // --- What happens ---

    /// The server said something that a call has to hear. The world knows it already.
    pub(crate) fn told(self, heard: Heard) {
        let next = {
            let known = self.known.peek();
            let Some(world) = &*known else {
                return;
            };
            heard.next_room(&self.session.peek(), world.me().id)
        };
        if let Some(room) = next {
            self.get_ready_for(room);
        }
        self.look_around();
        if let Heard::Event(event) = &heard
            && let veyvox_protocol::ServerEvent::Error { error } = &**event
        {
            self.toasts.warn(self.texts.refused(error));
        }
        self.act(|session, now| {
            if let Some(world) = &*self.known.peek() {
                heard.tell(session, world, now);
            }
        });
    }

    pub(crate) fn went_offline(self) {
        self.act(|session, now| session.set_online(false, now));
    }

    /// Takes what the world says about the call.
    pub(crate) fn look_around(self) {
        let room = self.session.peek().room();
        if let Some(room) = room {
            self.get_ready_for(room);
        }
        self.listen_to_changes();
        self.ring();
    }

    fn get_ready_for(mut self, room: Room) {
        let around = {
            let known = self.known.peek();
            let Some(world) = &*known else {
                return;
            };
            surroundings(world, room)
        };
        if around != self.within.peek().around {
            self.within.write().around = around.clone();
            self.act(|session, now| session.set_surroundings(around, now));
        }
    }

    fn now(self) -> Duration {
        self.within.peek().engine.uptime()
    }

    /// Does what the rules want, in the order in which they wanted it.
    fn do_actions(mut self) {
        if std::mem::replace(&mut self.within.write().is_acting, true) {
            // Whoever is at it does these too.
            return;
        }
        loop {
            let action = self.within.write().actions.pop_front();
            let Some(action) = action else {
                break;
            };
            self.do_action(action);
        }
        self.within.write().is_acting = false;
    }

    fn do_action(self, action: Action) {
        match action {
            Action::Say(event) => self.desk.say(event),
            Action::Order(order) => self.order(order),
            // Everything is closed, and the program goes on for the next time.
            Action::Rest => self.order(EngineOrder::Setup(Box::default())),
            Action::Moved { from, to } => {
                self.desk.change(|world| {
                    world.seat_moved(from, to);
                    Vec::new()
                });
                self.look_around();
            }
            Action::RingEnded(id) => self.desk.change(|world| {
                world.ring_ended(id);
                Vec::new()
            }),
            Action::Notice(notice) => {
                if self.is_blocked(notice) {
                    self.toasts.offer(
                        self.texts.get("mobile:android.deniedBlocked"),
                        self.texts.get("mobile:android.openSettings"),
                        self.open_settings,
                    );
                } else {
                    let (key, tone) = words(notice);
                    self.toasts.show(tone, self.texts.get(key));
                }
            }
            Action::Choose(choice) => self.set(|settings| match choice {
                Choice::DefaultMicrophone => settings.microphone = None,
                Choice::Camera(camera) => settings.camera = camera,
                Choice::NoSound => settings.screen.share_audio = false,
            }),
        }
    }

    /// Whether the system does not even ask any more, so that only its settings help.
    fn is_blocked(self, notice: Notice) -> bool {
        let permits = self.within.peek().host.permits();
        permits.is_some_and(|permits| match notice {
            Notice::NoMicrophone(Problem::Denied) | Notice::MicrophoneLost(Problem::Denied) => {
                permits.microphone == Allowed::OnlyInSettings
            }
            Notice::NoCamera(Problem::Denied) | Notice::CameraLost(Problem::Denied) => {
                permits.camera == Allowed::OnlyInSettings
            }
            _ => false,
        })
    }

    /// Everything that follows from another state of the call and is none of its rules.
    fn listen_to_changes(mut self) {
        let now = self.now();
        let (cues, own, is_over) = {
            let session = self.session.peek();
            let known = self.known.peek();
            let Some(world) = &*known else {
                return;
            };
            let mut within = self.within.write();
            let channel = session.room().filter(|room| !room.is_direct);
            within.quiet.note(
                Doing {
                    channel: channel.map(|room| room.id),
                    is_muted: session.is_muted(),
                    is_deafened: session.is_deafened(),
                    is_speaking: session.is_speaking(),
                },
                now,
            );
            let cues = within.ears.hear(Moment::of(&session, world));
            let own = (session.is_muted(), session.is_deafened());
            (cues, own, session.room().is_none())
        };
        for cue in cues {
            self.cue(cue);
        }
        self.choose(|choices| {
            if self.within.peek().own.is_some() {
                (choices.is_muted, choices.is_deafened) = own;
            }
            if is_over && !choices.remembers_own_view {
                choices.own_view = super::choices::OwnView::default();
            }
        });
        if is_over {
            self.stop_recording();
            self.forget_inspection();
        }
        let begins = self.within.write().plugged.begins(!is_over);
        if begins {
            // To hear when something is plugged in or taken out.
            self.ask_for_devices();
        }
        self.ring();
    }

    /// Rings for as long as a call waits, here or at the others.
    fn ring(mut self) {
        let here = self.known.peek().as_ref().and_then(|world| {
            // Whoever does not want to be disturbed sees the call and does not hear it.
            let ring = world.calls().ringing()?;
            (world.me().status != Status::Dnd).then_some(ring.conversation_id)
        });
        let there = self.session.peek().ringing().map(|ring| ring.id);
        let wanted = [here, there];
        let before = std::mem::replace(&mut self.within.write().rings, wanted);
        for (index, (cue, id)) in [
            (Cue::CallRinging, RINGING_HERE),
            (Cue::CallCalling, RINGING_THERE),
        ]
        .into_iter()
        .enumerate()
        {
            match (before[index], wanted[index]) {
                (before, wanted) if before == wanted => {}
                (_, Some(_)) => {
                    let volume = effect_volume(self.choices.peek().effects_volume);
                    self.play_as(id, Clip::Cue(cue), volume, true);
                }
                (_, None) => self.hush(id),
            }
        }
    }

    // --- What goes on by itself ---

    /// Hears the engine.
    async fn listen(self) {
        let engine = Rc::clone(&self.within.peek().engine);
        loop {
            match engine.next().await {
                EngineCall::Said(news) => self.heard(news),
                EngineCall::Ended => self.engine_ended(),
            }
        }
    }

    fn heard(mut self, news: EngineNews) {
        match news {
            EngineNews::Devices(devices) => {
                self.plugged(&devices);
                self.devices.set(devices.clone());
                self.act(|session, now| session.heard(EngineNews::Devices(devices), now));
            }
            EngineNews::Shareables(shareables) => self.shareables.set(Some(shareables)),
            EngineNews::Level { decibels, is_voice } => {
                if self.within.peek().is_measuring {
                    self.level.set(Some(Level { decibels, is_voice }));
                }
            }
            EngineNews::Placed(view, Some(place)) => {
                self.places.write().insert(view, place);
            }
            EngineNews::Placed(view, None) => {
                self.places.write().remove(&view);
                self.wholes.write().remove(&view);
            }
            EngineNews::Whole {
                view,
                width,
                height,
            } => {
                self.wholes.write().insert(view, (width, height));
            }
            // Whoever draws them knows.
            EngineNews::Pictures(_) => {}
            EngineNews::Played { id, was_heard } => {
                self.played.set(Some(Played { id, was_heard }));
            }
            EngineNews::Report(_, report) => self.inspected(report),
            news => self.act(|session, now| session.heard(news, now)),
        }
    }

    /// Tells of microphones that are new and of speakers that are gone.
    fn plugged(mut self, there: &Devices) {
        let now = self.now();
        let before = self.devices.peek().clone();
        let new = {
            let plugged = &mut self.within.write().plugged;
            plugged.new_microphone(&before, there, now)
        };
        if let Some(name) = new {
            let label = Some(name).filter(|name| !name.is_empty());
            let label = label.unwrap_or_else(|| self.texts.get("common:devices.unnamedAudioInput"));
            let words = self
                .texts
                .fill("common:devices.newAudioInput", &[("label", &label)]);
            self.toasts.show(Tone::Info, words);
        }

        let mut are_speakers_gone = false;
        self.set(|settings| are_speakers_gone = forget_what_is_gone(settings, there));
        if are_speakers_gone && self.session.peek().room().is_some() {
            let words = self.texts.get("voice:feedback.outputDisconnectedDefault");
            self.toasts.warn(words);
        }
    }

    /// Tells the next engine what the one before was told, apart from what the rules tell.
    fn engine_ended(mut self) {
        tracing::warn!("the engine of calls ended");
        self.places.write().clear();
        self.wholes.write().clear();
        self.level.set(None);
        self.within.write().rings = [None; 2];
        self.forget_inspection();
        self.act(Session::engine_ended);
        let (drawn, is_measuring, is_inspecting, knows_devices) = {
            let within = self.within.peek();
            (
                largest(within.drawn.values().copied()),
                within.is_measuring,
                within.inspecting > 0,
                within.knows_devices,
            )
        };
        if !drawn.is_empty() {
            self.order(EngineOrder::Draw(drawn));
        }
        if is_measuring {
            self.order(EngineOrder::Measure(true));
        }
        if is_inspecting {
            self.order(EngineOrder::Inspect(true));
        }
        if knows_devices {
            self.order(EngineOrder::Question(Question::Devices));
        }
    }

    /// Does what is due when it is due.
    async fn keep_time(mut self) {
        let changed = Rc::clone(&self.within.peek().changed);
        loop {
            let now = self.now();
            let timer = self.session.peek().next_timer();
            let is_in_call = self.session.peek().room().is_some();
            let look = is_in_call.then(|| self.within.peek().looks_at);
            let due = timer.into_iter().chain(look).min();
            let wait = due.map_or(LONGEST_SLEEP, |due| due.saturating_sub(now));
            tokio::select! {
                () = sleep(wait.min(LONGEST_SLEEP)) => {}
                () = changed.notified() => continue,
            }
            let now = self.now();
            if timer.is_some_and(|timer| timer <= now) {
                self.act(Session::wake);
            }
            if look.is_some_and(|look| look <= now) {
                self.within.write().looks_at = now + LOOK_EVERY;
                self.go_away_if_quiet(now);
            }
        }
    }

    /// Goes to the channel for people who are away once nothing happened for long.
    fn go_away_if_quiet(self, now: Duration) {
        self.listen_to_changes();
        let target = {
            let known = self.known.peek();
            let is_connected = self.session.peek().connection() == Connection::Connected;
            known
                .as_ref()
                .filter(|_| is_connected)
                .and_then(|world| self.within.peek().quiet.goes_to(world, now))
        };
        if let Some(target) = target {
            self.join(target);
        }
    }

    /// Nobody is signed in any more.
    fn hang_up(self) {
        self.act(|session, now| {
            session.leave(now);
        });
        self.order(EngineOrder::Setup(Box::default()));
        self.order(EngineOrder::Draw(Vec::new()));
        self.hush(RINGING_HERE);
        self.hush(RINGING_THERE);
    }
}

/// The largest that each thing is drawn.
fn largest(drawn: impl Iterator<Item = Drawn>) -> Vec<Drawn> {
    let mut views: BTreeMap<View, Drawn> = BTreeMap::new();
    for one in drawn {
        views
            .entry(one.view)
            .and_modify(|all| {
                all.longest = all.longest.max(one.longest);
                all.in_memory |= one.in_memory;
            })
            .or_insert(one);
    }
    views.into_values().collect()
}

#[cfg(test)]
mod tests {
    use veyvox_domain::ids::UserId;
    use veyvox_protocol::media::Source;

    use super::*;

    #[test]
    fn something_drawn_twice_is_as_large_as_the_larger_one() {
        let view = |user: u64| View {
            user_id: Some(UserId::new(user)),
            source: Source::Camera,
        };
        let drawn = |user, longest, in_memory| Drawn {
            view: view(user),
            longest,
            in_memory,
        };

        let all = largest(
            [
                drawn(1, 100, false),
                drawn(2, 50, false),
                drawn(1, 300, true),
            ]
            .into_iter(),
        );

        assert_eq!(all, [drawn(1, 300, true), drawn(2, 50, false)]);
    }
}
