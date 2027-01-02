//! The call this client is in: joining, leaving, and staying in it.
//!
//! Who is in a call is the server's to say. [`Session`] asks for a seat, hands what the
//! server says about media to [`Media`], and tells the engine what the devices should do.
//! Media goes on while the socket is away, so a short cut of it changes nothing at all.
//!
//! Time is counted from any fixed moment by a clock that goes on while the computer
//! sleeps: after an hour in a closed laptop nobody must hear its microphone.

mod camera;
mod direct;
mod microphone;
mod screen;
mod seat;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Duration,
};

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{
    ClientEvent, VoiceGame, VoiceStatus,
    admin::StreamingLimits,
    media::{MediaEvent, MediaRequest, Source},
};

use crate::{
    engine::{CaptureNews, Counters, EngineNews, EngineOrder, Problem, Setup},
    media::{Ended, Media, MediaAction, MediaState, RemoteTrack},
    quality::{Effort, default_limits},
    settings::CallSettings,
    shares::{RemoteShares, Seen, ShareWatchers},
    timers::Timers,
    watch::WatchList,
};

pub use direct::OutgoingRing;
pub use screen::SoundState;

use camera::Camera;
use microphone::Microphone;
use screen::Screen;

/// How long a call may take to begin.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the server keeps a seat for a client that lost its socket.
const SEAT_KEPT: Duration = Duration::from_secs(60);
/// After this long away the microphone must not come back unasked: a laptop that slept in
/// a call is opened hours later. The call stays selected, with a way to go back in.
const RETURN_WINDOW: Duration = Duration::from_secs(180);
const TICK: Duration = Duration::from_secs(5);

/// A call, by where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Room {
    /// The channel or the direct conversation.
    pub id: ConversationId,
    /// Whether it is a direct call.
    pub is_direct: bool,
}

/// How the call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Connection {
    /// There is none.
    #[default]
    None,
    /// It begins.
    Connecting,
    /// Everything works.
    Connected,
    /// It worked, and will again.
    Reconnecting,
}

/// Why there is no call where one was wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It could not be joined.
    NotJoined,
    /// It was lost, and is still selected for another try.
    Lost,
}

/// What somebody would say of a call over the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Quality {
    #[default]
    Unknown,
    Excellent,
    Good,
    Poor,
    Lost,
}

/// Something the person is told once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The call goes on on another device.
    JoinedElsewhere,
    /// The microphone cannot be used: others are only heard.
    NoMicrophone(Problem),
    /// The microphone that was used is gone or was forbidden, and with it one's voice.
    MicrophoneLost(Problem),
    /// The chosen microphone is gone, the one of the system is used instead.
    OtherMicrophone,
    /// The camera does not open.
    NoCamera(Problem),
    /// The camera that was used is gone or was forbidden.
    CameraLost(Problem),
    /// The other camera does not open; the one before goes on.
    CameraNotSwitched,
    /// The screen cannot be captured.
    NoScreen(Problem),
    /// What is heard on this computer cannot be captured.
    NoSound,
}

/// Something that is changed in the settings because of what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// The microphone of the system.
    DefaultMicrophone,
    /// This camera.
    Camera(Option<String>),
    /// A share without what is heard.
    NoSound,
}

/// What is to be done.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Tell the server. Only comes while there is a connection to it.
    Say(ClientEvent),
    /// Tell the engine, and start it if it does not run.
    Order(EngineOrder),
    /// The engine has nothing to do any more.
    Rest,
    /// This client is seen in another call now, before the server says so.
    Moved {
        /// The channel it was in.
        from: Option<ConversationId>,
        /// The channel it is in.
        to: Option<ConversationId>,
    },
    /// Nobody rings here any more: it was answered or declined.
    RingEnded(ConversationId),
    /// Tell the person.
    Notice(Notice),
    /// Change the settings.
    Choose(Choice),
}

/// What others impose on this client in its call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Imposed {
    /// By a moderator, by a permission, or by the channel for people who are away.
    pub is_muted: bool,
    /// By a moderator.
    pub is_deafened: bool,
}

/// What the rest of the app knows about the call of a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Surroundings {
    /// Who has a seat in it.
    pub people: BTreeSet<UserId>,
    /// Who of them says that they share nothing.
    pub not_sharing: BTreeSet<UserId>,
    /// What others impose on this client.
    pub imposed: Imposed,
    /// The quality of the voice channel, if its channels are known.
    pub voice_kbps: Option<i64>,
    /// Whether the account of this client has a seat in another call.
    pub is_elsewhere: bool,
}

/// What somebody switches in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Own {
    is_muted: bool,
    is_deafened: bool,
    /// The microphone only opens while a key is held.
    is_push_to_talk: bool,
}

/// The call that goes on.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is something else that happened or not"
)]
struct Call {
    room: Room,
    media: Media,
    /// It began at a moment at which the person was in it before.
    is_return: bool,
    /// The server gave a seat once. Until then losing it means that joining failed.
    has_joined: bool,
    /// The question for a seat waits for a connection.
    wants_seat: bool,
    /// Media questions that wait for a connection.
    unsent: Vec<(u32, MediaRequest)>,
    watch: WatchList,
    shares: RemoteShares,
    watchers: ShareWatchers,
    /// The camera goes on once the call has begun.
    starts_camera: bool,
    counters: Option<Counters>,
    /// What the connection was judged by the last time.
    rated: Option<(Duration, Counters)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timer {
    /// The call took too long to begin.
    Connect,
    Tick,
}

/// Media events of a call this client has not begun yet: an accepted direct call may start
/// before its news arrives.
#[derive(Debug)]
struct Early {
    id: ConversationId,
    events: Vec<MediaEvent>,
}

/// The call of this client, and everything it wants of one.
#[derive(Debug)]
pub struct Session {
    room: Option<Room>,
    connection: Connection,
    trouble: Option<Trouble>,
    quality: Quality,
    call: Option<Call>,
    early: Option<Early>,
    ringing: Option<OutgoingRing>,
    /// Direct calls that were ended here, with how many pings go before their end is known.
    ending: BTreeMap<ConversationId, u32>,

    settings: CallSettings,
    limits: StreamingLimits,
    effort: Effort,
    around: Surroundings,
    own: Own,
    game: Option<VoiceGame>,
    said: Option<VoiceStatus>,

    microphone: Microphone,
    camera: Camera,
    screen: Screen,
    /// People who are not heard here, until the call ends.
    silenced: BTreeSet<UserId>,
    /// How loud shares are, until they end.
    share_volumes: BTreeMap<UserId, u16>,
    silenced_shares: BTreeSet<UserId>,
    speaking: BTreeSet<UserId>,
    is_speaking: bool,
    /// What the engine was told, while it runs.
    setup: Option<Setup>,

    is_online: bool,
    last_online: Duration,
    last_tick: Duration,
    /// Before this moment an open socket proves nothing: the computer slept.
    trusts_socket_at: Duration,
    timers: Timers<Timer>,
    actions: VecDeque<Action>,
}

impl Session {
    /// Nobody is in a call yet.
    #[must_use]
    pub fn new(settings: CallSettings) -> Self {
        Self {
            room: None,
            connection: Connection::None,
            trouble: None,
            quality: Quality::Unknown,
            call: None,
            early: None,
            ringing: None,
            ending: BTreeMap::new(),
            settings,
            limits: default_limits(),
            effort: Effort::default(),
            around: Surroundings::default(),
            own: Own::default(),
            game: None,
            said: None,
            microphone: Microphone::default(),
            camera: Camera::default(),
            screen: Screen::default(),
            silenced: BTreeSet::new(),
            share_volumes: BTreeMap::new(),
            silenced_shares: BTreeSet::new(),
            speaking: BTreeSet::new(),
            is_speaking: false,
            setup: None,
            is_online: false,
            last_online: Duration::ZERO,
            last_tick: Duration::ZERO,
            trusts_socket_at: Duration::ZERO,
            timers: Timers::default(),
            actions: VecDeque::new(),
        }
    }

    // --- What there is to see ---

    /// The call that is selected, also when it was lost.
    #[must_use]
    pub const fn room(&self) -> Option<Room> {
        self.room
    }

    /// How it does.
    #[must_use]
    pub const fn connection(&self) -> Connection {
        self.connection
    }

    /// What went wrong with the last call.
    #[must_use]
    pub const fn trouble(&self) -> Option<Trouble> {
        self.trouble
    }

    /// How good the connection is.
    #[must_use]
    pub const fn quality(&self) -> Quality {
        self.quality
    }

    /// Whether closing the app would end something: a call, or one that rings from here.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        self.call.is_some() || self.ringing.is_some()
    }

    /// Whether the person muted themself.
    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.own.is_muted
    }

    /// Whether the person does not want to hear anybody.
    #[must_use]
    pub const fn is_deafened(&self) -> bool {
        self.own.is_deafened
    }

    /// What others impose on this client.
    #[must_use]
    pub const fn imposed(&self) -> Imposed {
        self.around.imposed
    }

    /// Whether the microphone may not be used, so that others are only heard.
    #[must_use]
    pub const fn is_listener(&self) -> bool {
        self.microphone.is_denied()
    }

    /// Whether this client shares a screen that others can watch.
    #[must_use]
    pub const fn is_sharing(&self) -> bool {
        self.screen.is_shared()
    }

    /// Whether the camera is on.
    #[must_use]
    pub const fn is_camera_on(&self) -> bool {
        self.camera.is_on()
    }

    /// Whether the camera is being opened.
    #[must_use]
    pub const fn is_camera_starting(&self) -> bool {
        self.camera.is_starting()
    }

    /// Whether what is heard on this computer is part of the share.
    #[must_use]
    pub const fn screen_sound(&self) -> SoundState {
        self.screen.sound()
    }

    /// The size of what is captured of the screen, once it is.
    #[must_use]
    pub const fn screen_size(&self) -> Option<(u32, u32)> {
        self.screen.size()
    }

    /// What others send.
    pub fn tracks(&self) -> impl Iterator<Item = &RemoteTrack> {
        self.call.iter().flat_map(|call| call.media.tracks())
    }

    /// Whether somebody else shares their screen. It stays so for a moment while their
    /// share is sent anew.
    #[must_use]
    pub fn shares(&self, user_id: UserId) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| call.shares.contains(user_id))
    }

    /// Whether the share of somebody is watched here.
    #[must_use]
    pub fn watches(&self, user_id: UserId) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| call.watch.watches(user_id))
    }

    /// Whether the camera is open for this client alone.
    #[must_use]
    pub const fn is_testing_camera(&self) -> bool {
        self.camera.is_tested()
    }

    /// Why the last test of the camera did not work, until the next one.
    #[must_use]
    pub const fn camera_problem(&self) -> Option<Problem> {
        self.camera.problem()
    }

    /// Whether the camera of somebody was closed here.
    #[must_use]
    pub fn is_camera_closed(&self, user_id: UserId) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| call.watch.is_closed(user_id))
    }

    /// Who watches the share of this client.
    #[must_use]
    pub fn watchers(&self) -> Option<&BTreeSet<UserId>> {
        self.call.as_ref().map(|call| call.watchers.shown())
    }

    /// Who speaks at the moment.
    #[must_use]
    pub const fn speaking(&self) -> &BTreeSet<UserId> {
        &self.speaking
    }

    /// Whether this client speaks at the moment.
    #[must_use]
    pub const fn is_speaking(&self) -> bool {
        self.is_speaking
    }

    /// Whether somebody else speaks at the moment.
    #[must_use]
    pub fn speaks(&self, user_id: UserId) -> bool {
        self.speaking.contains(&user_id)
    }

    /// Whether somebody is not heard here.
    #[must_use]
    pub fn is_silenced(&self, user_id: UserId) -> bool {
        self.silenced.contains(&user_id)
    }

    /// How loud the share of somebody is, in percent, and whether it is heard at all.
    #[must_use]
    pub fn share_volume(&self, user_id: UserId) -> (u16, bool) {
        let volume = self.share_volumes.get(&user_id).copied();
        (
            volume.unwrap_or(crate::settings::FULL_VOLUME),
            !self.silenced_shares.contains(&user_id),
        )
    }

    /// The last measurement of the connection.
    #[must_use]
    pub fn counters(&self) -> Option<&Counters> {
        self.call.as_ref()?.counters.as_ref()
    }

    /// What the person chose.
    #[must_use]
    pub const fn settings(&self) -> &CallSettings {
        &self.settings
    }

    /// What the server allows.
    #[must_use]
    pub const fn limits(&self) -> &StreamingLimits {
        &self.limits
    }

    // --- What the person does ---

    /// What was switched when the app ended the last time.
    pub fn restore(&mut self, is_muted: bool, is_deafened: bool, now: Duration) {
        self.own.is_muted = is_muted || is_deafened;
        self.own.is_deafened = is_deafened;
        self.own_changed(now);
    }

    /// Mutes or unmutes. Hearing nobody while speaking makes no sense, so unmuting ends that
    /// too. Nothing happens where others decided it.
    pub fn toggle_mute(&mut self, now: Duration) {
        if self.around.imposed.is_muted || self.around.imposed.is_deafened {
            return;
        }
        if self.own.is_muted && self.own.is_deafened {
            self.own.is_deafened = false;
        }
        self.own.is_muted = !self.own.is_muted;
        self.own_changed(now);
    }

    /// Hears nobody, which mutes too, or everybody again.
    pub fn toggle_deafen(&mut self, now: Duration) {
        if self.around.imposed.is_deafened {
            return;
        }
        self.own.is_deafened = !self.own.is_deafened;
        self.own.is_muted = self.own.is_deafened;
        self.own_changed(now);
    }

    /// Whether a key has to be held to speak. It starts muted.
    pub fn set_push_to_talk(&mut self, is_on: bool, now: Duration) {
        if self.own.is_push_to_talk != is_on {
            self.own.is_push_to_talk = is_on;
            self.own.is_muted = is_on || self.own.is_muted;
            self.own_changed(now);
        }
    }

    /// The key to speak is held, or let go.
    pub fn hold_to_talk(&mut self, is_held: bool, now: Duration) {
        if self.own.is_push_to_talk && self.own.is_muted == is_held {
            self.own.is_muted = !is_held;
            self.own_changed(now);
        }
    }

    /// Does not hear somebody until the call ends, or does again.
    pub fn silence(&mut self, user_id: UserId, is_silenced: bool) {
        if is_silenced {
            self.silenced.insert(user_id);
        } else {
            self.silenced.remove(&user_id);
        }
        self.set_up();
    }

    /// How loud the share of somebody is, in percent, and whether it is heard.
    pub fn set_share_volume(&mut self, user_id: UserId, volume: u16, is_heard: bool) {
        self.share_volumes.insert(user_id, volume);
        if is_heard {
            self.silenced_shares.remove(&user_id);
        } else {
            self.silenced_shares.insert(user_id);
        }
        self.set_up();
    }

    /// Watches the share of somebody, or no more.
    pub fn watch_share(&mut self, user_id: UserId, is_watched: bool, now: Duration) {
        if let Some(call) = &mut self.call {
            call.watch.watch_share(user_id, is_watched, now);
        }
        self.settle(now);
    }

    /// Does not receive the camera of somebody, or does again.
    pub fn close_camera_of(&mut self, user_id: UserId, is_closed: bool, now: Duration) {
        if let Some(call) = &mut self.call {
            call.watch.close_camera(user_id, is_closed, now);
        }
        self.settle(now);
    }

    /// How large the pictures of others are drawn, in device pixels on their longer side.
    pub fn set_drawn(&mut self, drawn: BTreeMap<(UserId, Source), u32>, now: Duration) {
        if let Some(call) = &mut self.call {
            call.watch.set_drawn(drawn, now);
        }
        self.settle(now);
    }

    /// Whether the window can be seen.
    pub fn set_visible(&mut self, is_visible: bool, now: Duration) {
        if let Some(call) = &mut self.call {
            call.watch.set_visible(is_visible, now);
        }
        self.settle(now);
    }

    /// The person chose something else.
    pub fn set_settings(&mut self, settings: CallSettings, now: Duration) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        self.choices_changed(now);
    }

    /// What the server allows.
    pub fn set_limits(&mut self, limits: StreamingLimits, now: Duration) {
        if self.limits == limits {
            return;
        }
        self.limits = limits;
        self.choices_changed(now);
    }

    /// How much this device can do at the moment.
    pub fn set_effort(&mut self, effort: Effort, now: Duration) {
        if self.effort == effort {
            return;
        }
        self.effort = effort;
        self.send_camera();
        self.update_share_quality();
        self.settle(now);
    }

    /// The game this client is in, which others see.
    pub fn set_game(&mut self, game: Option<VoiceGame>, now: Duration) {
        if self.game == game {
            return;
        }
        self.game = game;
        self.say_status();
        self.settle(now);
    }

    /// A game talks to the server, or not any more. A shared screen leaves it room on the
    /// upload meanwhile.
    pub fn set_game_connected(&mut self, is_connected: bool, now: Duration) {
        self.screen.hold_back(is_connected);
        self.update_share_quality();
        self.settle(now);
    }

    // --- What happens ---

    /// What the rest of the app knows about the call changed.
    pub fn set_surroundings(&mut self, around: Surroundings, now: Duration) {
        if self.around == around {
            return;
        }
        let imposed_before = self.around.imposed;
        self.around = around;
        self.update_voice_quality();
        if self.around.imposed == imposed_before {
            self.update_shares(now);
            self.settle(now);
        } else {
            self.own_changed(now);
        }
    }

    /// Whether there is a connection to the server, with the session there was before. Of a
    /// new one tell [`Self::renewed`] instead: it knows nothing of what waited.
    pub fn set_online(&mut self, is_online: bool, now: Duration) {
        if self.is_online && !is_online {
            self.note_online(now);
        }
        self.is_online = is_online;
        if let Some(call) = &mut self.call {
            call.media.set_online(is_online, now);
        }
        if is_online {
            self.say_what_waited();
        }
        self.settle(now);
    }

    /// The way of this device to the network is another one.
    pub fn network_changed(&mut self, now: Duration) {
        if let Some(call) = &mut self.call {
            call.media.network_changed(now);
        }
        self.settle(now);
    }

    /// The engine says something.
    pub fn heard(&mut self, news: EngineNews, now: Duration) {
        match news {
            EngineNews::Link(link, news) => {
                if let Some(call) = &mut self.call {
                    call.media.heard(link, news, now);
                }
            }
            EngineNews::Capture(news) => self.captured(news, now),
            EngineNews::Speaking { own, others } => {
                self.is_speaking = own;
                self.speaking = others.into_iter().collect();
            }
            EngineNews::Counters(_, counters) => self.measured(counters, now),
            EngineNews::Devices(devices) => {
                let there = devices.microphones.into_iter().map(|it| it.id).collect();
                self.microphones_changed(there, now);
            }
            // Nothing of the rest changes what a call does.
            EngineNews::Shareables(_)
            | EngineNews::Level { .. }
            | EngineNews::Report(..)
            | EngineNews::Placed(..)
            | EngineNews::Whole { .. }
            | EngineNews::Pictures(_)
            | EngineNews::Played { .. } => return,
        }
        self.settle(now);
    }

    /// The engine ended. Everything it did is told again to the next one.
    pub fn engine_ended(&mut self, now: Duration) {
        self.setup = None;
        self.speaking.clear();
        self.is_speaking = false;
        self.microphone.closed();
        self.screen.closed();
        if let Some(call) = &mut self.call {
            call.media.engine_ended();
            call.media.restart(now);
        }
        self.set_up();
        self.settle(now);
    }

    // --- Time ---

    /// The next thing to do.
    pub fn next_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    /// When [`wake`](Self::wake) is to be called at the latest.
    #[must_use]
    pub fn next_timer(&self) -> Option<Duration> {
        let of_call = self.call.iter().flat_map(|call| {
            [
                call.media.next_timer(),
                call.watch.next(),
                call.shares.next(),
                call.watchers.next(),
            ]
        });
        of_call.chain([self.timers.next()]).flatten().min()
    }

    /// Does what is due.
    pub fn wake(&mut self, now: Duration) {
        while let Some(timer) = self.timers.take(now) {
            match timer {
                Timer::Connect => self.took_too_long(now),
                Timer::Tick => self.tick(now),
            }
        }
        if let Some(call) = &mut self.call {
            call.media.wake(now);
            call.watch.wake(now);
            call.watchers.wake(now);
            let ended = call.shares.wake(now);
            self.shares_ended(&ended, now);
        }
        self.settle(now);
    }

    /// Hands on what the media of the call wants, until it wants nothing more.
    fn settle(&mut self, now: Duration) {
        loop {
            let Some(call) = &mut self.call else {
                return;
            };
            for (user_id, source, size) in call.watch.take_changes() {
                call.media.watch(user_id, source, size, now);
            }
            let Some(action) = call.media.next_action() else {
                return;
            };
            self.media_wants(action, now);
        }
    }

    fn media_wants(&mut self, action: MediaAction, now: Duration) {
        match action {
            MediaAction::Ask { id, request } => {
                if self.is_online {
                    self.say(ClientEvent::VoiceMedia { id, request });
                } else if let Some(call) = &mut self.call {
                    call.unsent.push((id, request));
                }
            }
            MediaAction::StartOver => self.take_seat(),
            MediaAction::Order { link, order } => {
                self.set_up();
                self.order(EngineOrder::Link(link, order));
            }
            MediaAction::StateChanged(state) => self.media_state_changed(state, now),
            MediaAction::TracksChanged => {
                if let Some(call) = &mut self.call {
                    let sent = call.media.tracks();
                    let sent = sent.map(|it| (it.track.user_id, it.track.source));
                    call.watch.set_sent(sent.collect(), now);
                }
                self.update_shares(now);
            }
            MediaAction::Ended { source, why } => self.source_ended(source, why, now),
            MediaAction::Unplayable(source) => self.picture_unplayable(source),
            MediaAction::Watched { source, by } => {
                if let Some(call) = &mut self.call {
                    call.watchers.update(source, by, now);
                }
            }
        }
    }

    fn media_state_changed(&mut self, state: MediaState, now: Duration) {
        let Some(call) = &mut self.call else {
            return;
        };
        match state {
            MediaState::Starting | MediaState::Closed => return,
            MediaState::Connected => {
                call.shares.started(now);
                self.connection = Connection::Connected;
            }
            MediaState::Reconnecting | MediaState::Unavailable => {
                self.connection = Connection::Reconnecting;
                self.quality = Quality::Lost;
            }
        }
        if matches!(state, MediaState::Connected | MediaState::Unavailable) {
            // Without the media program the seat is taken all the same: sound comes when it does.
            call.has_joined = true;
            self.timers.cancel(&Timer::Connect);
        }
        self.trouble = None;
        if state == MediaState::Connected
            && self
                .call
                .as_mut()
                .is_some_and(|call| std::mem::take(&mut call.starts_camera))
            && !self.camera.is_wanted()
        {
            self.toggle_camera(now);
        }
        self.update_shares(now);
    }

    /// Something of this client is not sent any more, and it was not the person who ended it.
    fn source_ended(&mut self, source: Source, why: Ended, now: Duration) {
        tracing::warn!(?source, ?why, "something is not sent any more");
        match source {
            Source::Microphone => {}
            Source::Camera => self.end_camera(now),
            Source::Screen => self.stop_sharing(now),
            Source::ScreenAudio => self.sound_ended(),
        }
    }

    fn captured(&mut self, news: CaptureNews, now: Duration) {
        match news {
            CaptureNews::MicrophoneOpened { turn } => self.microphone_opened(turn),
            CaptureNews::MicrophoneFailed { turn, problem } => {
                self.microphone_failed(turn, problem, now);
            }
            CaptureNews::CameraOpened {
                turn,
                width,
                height,
            } => self.camera_opened(turn, (width, height)),
            CaptureNews::CameraFailed { turn, problem } => self.camera_failed(turn, problem, now),
            CaptureNews::ScreenOpened {
                turn,
                width,
                height,
            } => self.screen_opened(turn, (width, height)),
            CaptureNews::ScreenFailed { turn, problem } => self.screen_failed(turn, problem, now),
            CaptureNews::SoundOpened { turn } => self.sound_opened(turn),
            CaptureNews::SoundFailed { turn } => self.sound_failed(turn, now),
        }
    }

    // --- Shares of others ---

    fn update_shares(&mut self, now: Duration) {
        let Some(call) = &mut self.call else {
            return;
        };
        let mut sent = BTreeSet::new();
        let mut people = self.around.people.clone();
        for track in call.media.tracks() {
            people.insert(track.track.user_id);
            if track.track.source == Source::Screen {
                sent.insert(track.track.user_id);
            }
        }
        let seen = Seen {
            sent: &sent,
            people: &people,
            stopped: &self.around.not_sharing,
            is_connected: call.media.state() == MediaState::Connected,
        };
        let ended = call.shares.update(seen, now);
        self.shares_ended(&ended, now);
    }

    fn shares_ended(&mut self, ended: &[UserId], now: Duration) {
        for user_id in ended {
            if let Some(call) = &mut self.call {
                call.watch.watch_share(*user_id, false, now);
            }
            self.share_volumes.remove(user_id);
            self.silenced_shares.remove(user_id);
        }
        if !ended.is_empty() {
            self.set_up();
        }
    }

    // --- Telling others ---

    fn say(&mut self, event: ClientEvent) {
        self.actions.push_back(Action::Say(event));
    }

    fn order(&mut self, order: EngineOrder) {
        self.actions.push_back(Action::Order(order));
    }

    fn notice(&mut self, notice: Notice) {
        self.actions.push_back(Action::Notice(notice));
    }

    /// What everybody sees of this client: what it switched, or what was imposed on it.
    fn status(&self) -> VoiceStatus {
        let imposed = self.around.imposed;
        VoiceStatus {
            is_muted: self.own.is_muted || imposed.is_muted,
            is_deafened: self.own.is_deafened || imposed.is_deafened,
            is_camera_on: self.camera.is_on(),
            is_screen_sharing: self.screen.is_shared(),
            game: self.game.clone(),
        }
    }

    /// Tells the others, unless they know already.
    fn say_status(&mut self) {
        let status = self.status();
        if self.room.is_some() && self.is_online && self.said.as_ref() != Some(&status) {
            self.said = Some(status.clone());
            self.say(ClientEvent::VoiceStatus { status });
        }
    }

    /// Says what could not be said without a connection.
    fn say_what_waited(&mut self) {
        let Some(call) = &mut self.call else {
            return;
        };
        if std::mem::take(&mut call.wants_seat) {
            self.take_seat();
            return;
        }
        for (id, request) in std::mem::take(&mut call.unsent) {
            self.say(ClientEvent::VoiceMedia { id, request });
        }
        self.say_status();
    }

    fn own_changed(&mut self, now: Duration) {
        self.set_up();
        let is_silenced = self.is_microphone_silent();
        if let Some(call) = &mut self.call {
            call.media.set_muted(is_silenced, now);
        }
        self.say_status();
        self.update_shares(now);
        self.settle(now);
    }

    fn choices_changed(&mut self, now: Duration) {
        if let Some(call) = &mut self.call {
            call.watch.set_receive(self.settings.receive, now);
        }
        self.camera_choice_changed();
        self.screen_choice_changed(now);
        self.set_up();
        self.settle(now);
    }

    /// Tells the engine what every device should do, if that changed.
    fn set_up(&mut self) {
        let wanted = self.wanted_setup();
        if wanted == self.setup {
            return;
        }
        self.setup.clone_from(&wanted);
        match wanted {
            Some(setup) => self.order(EngineOrder::Setup(Box::new(setup))),
            None => self.actions.push_back(Action::Rest),
        }
    }

    /// `None` if nothing needs the engine.
    fn wanted_setup(&self) -> Option<Setup> {
        if !self.is_busy() && !self.camera.is_tested() {
            return None;
        }
        Some(Setup {
            microphone: self.microphone_setup().filter(|_| self.is_busy()),
            speakers: self.call.as_ref().map(|_| self.speaker_setup()),
            camera: self.camera.setup(),
            screen: self.screen.setup(),
        })
    }
}

/// The number of the next opening of a device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Turn(u32);

impl Turn {
    const fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }
}
