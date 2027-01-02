use std::collections::BTreeSet;

use rstest::rstest;
use serde_json::json;
use veyvox_protocol::{
    ActiveCall, CallState, ServerEvent, VoiceEnd,
    admin::Resolution,
    media::{Direction, Track},
};

use super::*;
use crate::{
    engine::{Codec, ConnectionState, Device, Devices, Layer, Link, LinkNews, LinkOrder},
    quality::{Effort, ScreenCodec},
    settings::GATE_RANGE,
};

const ME: UserId = UserId::new(1);
const BOB: UserId = UserId::new(2);
const VOICE: ConversationId = ConversationId::new(10);
const OTHER: ConversationId = ConversationId::new(11);
const DIRECT: ConversationId = ConversationId::new(12);
const HD: (u32, u32) = (1_280, 720);
const FULL_HD: (u32, u32) = (1_920, 1_080);

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// A session with a server and an engine that do what they are asked, unless told otherwise.
#[expect(clippy::struct_excessive_bools, reason = "each is told on its own")]
struct Scene {
    session: Session,
    now: Duration,
    /// What the server was told, without media and the status.
    said: Vec<ClientEvent>,
    asked: Vec<MediaRequest>,
    status: Option<VoiceStatus>,
    setup: Setup,
    is_engine_resting: bool,
    notices: Vec<Notice>,
    choices: Vec<Choice>,
    moves: Vec<(Option<ConversationId>, Option<ConversationId>)>,
    /// What the server refuses to take.
    refuses: Option<Source>,
    /// What the engine can send pictures with.
    sends: Vec<Codec>,
    /// Devices that do not work.
    broken_microphone: Option<Problem>,
    broken_camera: Option<(Option<String>, Problem)>,
    /// What pictures went out with, in order.
    codecs: Vec<Codec>,
    /// What was changed about what is sent.
    tuned: Vec<(Source, Vec<Layer>)>,
    is_sound_broken: bool,
    /// The system still asks what to share.
    is_screen_awaited: bool,
    gives_seats: bool,
    pings: usize,
    links: usize,
    last_track: u32,
    room: Option<ConversationId>,
}

impl Scene {
    fn new() -> Self {
        let mut session = Session::new(CallSettings::default());
        session.set_online(true, Duration::ZERO);
        Self {
            session,
            now: seconds(1_000),
            said: Vec::new(),
            asked: Vec::new(),
            status: None,
            setup: Setup::default(),
            is_engine_resting: true,
            notices: Vec::new(),
            choices: Vec::new(),
            moves: Vec::new(),
            refuses: None,
            sends: Vec::new(),
            broken_microphone: None,
            broken_camera: None,
            codecs: Vec::new(),
            tuned: Vec::new(),
            is_sound_broken: false,
            is_screen_awaited: false,
            gives_seats: true,
            pings: 0,
            links: 0,
            last_track: 0,
            room: None,
        }
    }

    /// In a voice channel, with everything working and nothing asked so far.
    fn in_channel() -> Self {
        Self::in_channel_with(Vec::new())
    }

    fn in_channel_with(sends: Vec<Codec>) -> Self {
        let mut scene = Self::new();
        scene.sends = sends;
        scene.act(|it, now| it.join(VOICE, now));
        assert_eq!(scene.session.connection(), Connection::Connected);
        scene.forget();
        scene
    }

    fn in_direct_call() -> Self {
        let mut scene = Self::new();
        scene.act(|it, now| it.answer(DIRECT, false, now));
        assert_eq!(scene.session.connection(), Connection::Connected);
        scene.forget();
        scene
    }

    fn sharing() -> Self {
        Self::sharing_with(Vec::new())
    }

    /// A share of a computer that sends pictures with these.
    fn sharing_with(sends: Vec<Codec>) -> Self {
        let mut scene = Self::in_channel_with(sends);
        scene.act(|it, now| it.stage_screen(Some("screen:0".to_owned()), now));
        scene.act(Session::start_sharing);
        scene
    }

    fn forget(&mut self) {
        self.said.clear();
        self.asked.clear();
        self.notices.clear();
        self.moves.clear();
        self.pings = 0;
    }

    fn act(&mut self, act: impl FnOnce(&mut Session, Duration)) {
        act(&mut self.session, self.now);
        self.settle();
    }

    fn told(&mut self, event: &ServerEvent) {
        self.act(|it, now| it.told(event, now));
    }

    fn media(&mut self, channel_id: ConversationId, event: MediaEvent) {
        self.told(&ServerEvent::VoiceMedia { channel_id, event });
    }

    fn ready(&mut self, channel_id: ConversationId, tracks: Vec<Track>) {
        self.media(
            channel_id,
            MediaEvent::Ready {
                rtp_capabilities: json!({}),
                send: json!({}),
                receive: json!({}),
                tracks,
            },
        );
    }

    fn capture(&mut self, news: CaptureNews) {
        self.act(|it, now| it.heard(EngineNews::Capture(news), now));
    }

    fn change(&mut self, change: impl FnOnce(&mut CallSettings)) {
        let mut settings = self.session.settings().clone();
        change(&mut settings);
        self.act(|it, now| it.set_settings(settings, now));
    }

    fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while let Some(at) = self.session.next_timer().filter(|at| *at <= end) {
            self.now = self.now.max(at);
            self.act(Session::wake);
        }
        self.now = end;
    }

    fn settle(&mut self) {
        while let Some(action) = self.session.next_action() {
            match action {
                Action::Say(event) => self.serve(event),
                Action::Order(EngineOrder::Setup(setup)) => {
                    self.is_engine_resting = false;
                    let before = std::mem::replace(&mut self.setup, *setup);
                    self.open_devices(&before);
                }
                Action::Order(
                    order @ (EngineOrder::Question(_)
                    | EngineOrder::Draw(_)
                    | EngineOrder::Measure(_)
                    | EngineOrder::Inspect(_)
                    | EngineOrder::Play(_)
                    | EngineOrder::PlayAt(..)
                    | EngineOrder::Hush(_)),
                ) => panic!("not of a call: {order:?}"),
                Action::Order(EngineOrder::Link(link, order)) => {
                    assert!(!self.is_engine_resting, "the engine runs: {order:?}");
                    self.obey(link, order);
                }
                Action::Rest => {
                    self.is_engine_resting = true;
                    self.setup = Setup::default();
                }
                Action::Moved { from, to } => self.moves.push((from, to)),
                Action::RingEnded(_) => {}
                Action::Notice(notice) => self.notices.push(notice),
                Action::Choose(choice) => self.choices.push(choice),
            }
        }
    }

    fn serve(&mut self, event: ClientEvent) {
        assert!(self.session.is_online, "{event:?}");
        match event {
            ClientEvent::VoiceMedia { id, request } => {
                let is_refused = matches!(&request, MediaRequest::Publish { source, .. }
                    if Some(*source) == self.refuses);
                self.asked.push(request);
                self.last_track += 1;
                let track = json!({ "track": format!("own-{}", self.last_track) });
                let answer = MediaEvent::Answer {
                    id,
                    data: (!is_refused).then_some(track),
                    error: is_refused.then(|| "no".to_owned()),
                };
                let room = self.room.expect("a seat");
                self.session.told(
                    &ServerEvent::VoiceMedia {
                        channel_id: room,
                        event: answer,
                    },
                    self.now,
                );
            }
            ClientEvent::VoiceStatus { status } => self.status = Some(status),
            ClientEvent::Ping { .. } => self.pings += 1,
            event => {
                self.said.push(event.clone());
                if let ClientEvent::VoiceJoin { channel_id: id }
                | ClientEvent::DmCallAccept { dm_channel_id: id } = event
                    && self.gives_seats
                {
                    self.room = Some(id);
                    // The answer comes after everything this client says at once.
                    self.settle();
                    self.ready(id, Vec::new());
                }
            }
        }
    }

    fn open_devices(&mut self, before: &Setup) {
        let setup = self.setup.clone();
        if let Some(it) = &setup.microphone {
            let is_new = before.microphone.as_ref().map(|it| it.turn) != Some(it.turn);
            let news = match self.broken_microphone {
                Some(problem) => CaptureNews::MicrophoneFailed {
                    turn: it.turn,
                    problem,
                },
                None => CaptureNews::MicrophoneOpened { turn: it.turn },
            };
            if is_new {
                self.capture(news);
            }
        }
        if let Some(it) = &setup.camera
            && before.camera.as_ref() != Some(it)
        {
            let turn = it.turn;
            let news = match &self.broken_camera {
                Some((device, problem)) if *device == it.device => CaptureNews::CameraFailed {
                    turn,
                    problem: *problem,
                },
                _ => {
                    let (width, height) = it.capture.size.unwrap_or(HD);
                    CaptureNews::CameraOpened {
                        turn,
                        width,
                        height,
                    }
                }
            };
            self.capture(news);
        }
        if let Some(it) = &setup.screen {
            let turn = it.turn;
            if self.is_screen_awaited {
                return;
            }
            if before.screen.as_ref().map(|it| it.turn) != Some(turn) {
                let (width, height) = FULL_HD;
                self.capture(CaptureNews::ScreenOpened {
                    turn,
                    width,
                    height,
                });
            }
            if it.has_sound && before.screen.as_ref().is_none_or(|it| !it.has_sound) {
                self.capture(if self.is_sound_broken {
                    CaptureNews::SoundFailed { turn }
                } else {
                    CaptureNews::SoundOpened { turn }
                });
            }
        }
    }

    fn obey(&mut self, link: Link, order: LinkOrder) {
        let news = match order {
            LinkOrder::Open { .. } => {
                self.links += 1;
                LinkNews::Opened {
                    capabilities: json!({}),
                    sends: self.sends.clone(),
                }
            }
            LinkOrder::Tune { source, layers, .. } => {
                self.tuned.push((source, layers));
                return;
            }
            LinkOrder::Send {
                source,
                turn,
                outgoing,
            } => {
                self.codecs.extend(outgoing.codec);
                let ask = LinkNews::Ask {
                    ticket: turn,
                    request: MediaRequest::Publish {
                        source,
                        rtp_parameters: json!({}),
                        sizes: Vec::new(),
                    },
                };
                self.act(|it, now| it.heard(EngineNews::Link(link, ask), now));
                LinkNews::Sent { source, turn }
            }
            _ => return,
        };
        self.act(|it, now| it.heard(EngineNews::Link(link, news), now));
    }

    fn published(&self) -> Vec<Source> {
        let sources = self.asked.iter().filter_map(|it| match it {
            MediaRequest::Publish { source, .. } => Some(*source),
            _ => None,
        });
        sources.collect()
    }

    fn joins(&self) -> usize {
        let joins = self.said.iter();
        joins
            .filter(|it| {
                matches!(
                    it,
                    ClientEvent::VoiceJoin { .. } | ClientEvent::DmCallAccept { .. }
                )
            })
            .count()
    }

    fn status(&self) -> &VoiceStatus {
        self.status.as_ref().expect("a status was said")
    }

    /// The socket is away for a time, and the server has forgotten this client.
    fn comes_back_after(&mut self, away: Duration, has_seat: bool, is_elsewhere: bool) {
        self.act(|it, now| it.set_online(false, now));
        self.wait(away);
        self.act(|it, now| {
            it.set_surroundings(
                Surroundings {
                    is_elsewhere,
                    ..Surroundings::default()
                },
                now,
            );
        });
        let calls = direct_calls();
        self.act(|it, now| it.renewed(&calls, has_seat, now));
    }
}

fn track(source: Source) -> Track {
    Track {
        track: format!("{source:?}-bob"),
        user_id: BOB,
        source,
    }
}

// --- Joining ---

#[test]
fn joining_asks_for_a_seat_tells_the_status_and_sends_the_voice() {
    let mut scene = Scene::new();
    scene.act(|it, now| it.join(VOICE, now));

    assert_eq!(scene.said, [ClientEvent::VoiceJoin { channel_id: VOICE }]);
    assert_eq!(scene.moves, [(None, Some(VOICE))]);
    assert_eq!(scene.status(), &VoiceStatus::default());
    assert_eq!(scene.session.connection(), Connection::Connected);
    assert_eq!(scene.published(), [Source::Microphone]);
}

#[test]
fn a_seat_is_asked_for_as_soon_as_there_is_a_connection() {
    let mut scene = Scene::new();
    scene.act(|it, now| it.set_online(false, now));
    scene.act(|it, now| it.join(VOICE, now));
    scene.wait(seconds(1));
    assert_eq!(scene.said, []);

    scene.act(|it, now| it.set_online(true, now));

    assert_eq!(scene.joins(), 1);
    assert_eq!(scene.session.connection(), Connection::Connected);
}

#[test]
fn joining_the_same_call_again_does_nothing() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.join(VOICE, now));

    assert_eq!(scene.said, []);
    assert_eq!(scene.links, 1);
}

#[test]
fn who_is_moved_has_a_seat_already() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    scene.room = Some(OTHER);
    scene.act(|it, now| it.moved(VOICE, OTHER, now));
    scene.ready(OTHER, Vec::new());

    assert_eq!(scene.said, []);
    assert_eq!(scene.moves, [(Some(VOICE), Some(OTHER))]);
    assert_eq!(scene.session.connection(), Connection::Connected);
    assert!(!scene.session.is_camera_on());
}

#[test]
fn media_that_was_offered_before_the_call_began_is_used() {
    let mut scene = Scene::new();
    scene.gives_seats = false;
    scene.room = Some(DIRECT);
    scene.act(|it, _| it.call(DIRECT, false));
    scene.ready(DIRECT, Vec::new());
    scene.told(&ServerEvent::DmCallAccepted {
        dm_channel_id: DIRECT,
        answered_by_user_id: BOB,
    });

    assert_eq!(scene.session.connection(), Connection::Connected);
    assert_eq!(scene.published(), [Source::Microphone]);
}

#[test]
fn a_refusal_leaves_no_call_behind() {
    let mut scene = Scene::new();
    scene.gives_seats = false;
    scene.act(|it, now| it.join(VOICE, now));
    scene.said.clear();
    scene.act(|it, now| it.seat_lost(VOICE, Some(VoiceEnd::Rejected), now));

    assert_eq!(scene.said, []);
    assert_eq!(scene.session.room(), None);
    assert_eq!(scene.session.trouble(), Some(Trouble::NotJoined));
    assert!(scene.is_engine_resting);
}

#[test]
fn a_call_without_media_gives_its_seat_back() {
    let mut scene = Scene::new();
    scene.gives_seats = false;
    scene.act(|it, now| it.join(VOICE, now));
    scene.wait(seconds(15));

    assert_eq!(scene.said.last(), Some(&ClientEvent::VoiceLeave {}));
    assert_eq!(scene.session.room(), None);
    assert_eq!(scene.session.trouble(), Some(Trouble::NotJoined));
}

#[test]
fn a_call_that_could_not_be_joined_again_stays_selected() {
    let mut scene = Scene::in_channel();
    scene.act(Session::give_up);
    scene.gives_seats = false;
    scene.act(Session::retry);
    scene.wait(seconds(15));

    assert_eq!(scene.session.room().map(|room| room.id), Some(VOICE));
    assert_eq!(scene.session.trouble(), Some(Trouble::Lost));
}

#[test]
fn there_is_a_seat_even_while_the_media_program_is_away() {
    let mut scene = Scene::new();
    scene.gives_seats = false;
    scene.act(|it, now| it.join(VOICE, now));
    scene.room = Some(VOICE);
    scene.media(VOICE, MediaEvent::Unavailable);
    scene.wait(seconds(100));
    assert_eq!(scene.session.connection(), Connection::Reconnecting);

    scene.ready(VOICE, Vec::new());

    assert_eq!(scene.session.connection(), Connection::Connected);
}

// --- Leaving ---

#[test]
fn leaving_closes_every_device() {
    let mut scene = Scene::sharing();
    scene.act(Session::toggle_camera);
    scene.act(Session::leave);

    assert_eq!(scene.said, [ClientEvent::VoiceLeave {}]);
    assert_eq!(scene.moves, [(Some(VOICE), None)]);
    assert_eq!(scene.session.room(), None);
    assert_eq!(scene.session.connection(), Connection::None);
    assert!(scene.is_engine_resting);
    assert!(!scene.session.is_camera_on() && !scene.session.is_sharing());
    assert_eq!(scene.session.next_timer(), None);
}

#[test]
fn leaving_ends_the_wait_for_a_seat() {
    let mut scene = Scene::new();
    scene.act(|it, now| it.set_online(false, now));
    scene.act(|it, now| it.join(VOICE, now));
    scene.act(Session::leave);
    scene.act(|it, now| it.set_online(true, now));

    assert_eq!(scene.said, []);
}

#[test]
fn a_call_on_another_device_ends_this_one() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.seat_lost(VOICE, Some(VoiceEnd::Displaced), now));

    assert_eq!(scene.notices, [Notice::JoinedElsewhere]);
    assert_eq!(scene.session.room(), None);
    assert_eq!(scene.session.trouble(), None);
    scene.act(|it, now| it.renewed(&[], false, now));
    assert_eq!(scene.said, []);
}

// --- Coming back ---

#[test]
fn a_new_session_takes_the_seat_again() {
    let mut scene = Scene::in_channel();
    scene.comes_back_after(seconds(5), false, false);

    assert_eq!(scene.said, [ClientEvent::VoiceJoin { channel_id: VOICE }]);
    assert_eq!(scene.session.connection(), Connection::Connected);
}

#[test]
fn a_new_session_is_not_asked_what_was_meant_for_the_old_one() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.set_online(false, now));
    scene.act(Session::toggle_camera);
    assert_eq!(cameras(&scene), 0);

    scene.act(|it, now| it.renewed(&[], false, now));

    // Only what the new seat asks for.
    assert_eq!(scene.joins(), 1);
    assert_eq!(cameras(&scene), 1);
}

#[test]
fn a_session_that_goes_on_is_asked_what_waited() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.set_online(false, now));
    scene.act(Session::toggle_camera);

    scene.act(|it, now| it.set_online(true, now));

    assert_eq!(scene.joins(), 0);
    assert_eq!(cameras(&scene), 1);
}

fn cameras(scene: &Scene) -> usize {
    let published = scene.published().into_iter();
    published.filter(|it| *it == Source::Camera).count()
}

#[test]
fn a_direct_call_is_accepted_again() {
    let mut scene = Scene::in_direct_call();
    scene.comes_back_after(seconds(5), false, false);

    let accept = ClientEvent::DmCallAccept {
        dm_channel_id: DIRECT,
    };
    assert_eq!(scene.said, [accept]);
}

#[test]
fn a_direct_call_that_ended_meanwhile_is_not_asked_for() {
    let mut scene = Scene::in_direct_call();
    scene.act(|it, now| it.renewed(&[], false, now));

    assert_eq!(scene.said, []);
    assert_eq!(scene.session.room(), None);
}

#[rstest]
#[case::a_seat_elsewhere(5, false, true, 0)]
#[case::its_own_old_seat(30, true, false, 1)]
#[case::the_seat_of_another_device(70, true, false, 0)]
fn a_seat_belongs_to_whoever_sits_there(
    #[case] away: u64,
    #[case] has_seat: bool,
    #[case] is_elsewhere: bool,
    #[case] joins: usize,
) {
    let mut scene = Scene::in_channel();
    scene.comes_back_after(seconds(away), has_seat, is_elsewhere);

    assert_eq!(scene.joins(), joins);
    assert_eq!(scene.session.room().is_some(), joins > 0);
}

#[test]
fn the_microphone_does_not_open_unasked_after_a_long_time_away() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.set_online(false, now));
    scene.wait(seconds(200));
    assert!(scene.is_engine_resting);
    assert_eq!(scene.session.trouble(), Some(Trouble::Lost));
    assert_eq!(scene.session.room().map(|room| room.id), Some(VOICE));

    scene.act(|it, now| it.renewed(&[], false, now));

    assert_eq!(scene.said, []);
}

#[test]
fn nor_after_the_computer_slept_which_no_timer_notices() {
    let mut scene = Scene::in_channel();
    scene.now += seconds(3_600);
    scene.act(|it, now| it.renewed(&[], false, now));

    assert_eq!(scene.said, []);
    assert_eq!(scene.session.trouble(), Some(Trouble::Lost));
}

#[test]
fn nor_when_the_dead_socket_is_noticed_late_after_the_sleep() {
    let mut scene = Scene::in_channel();
    scene.now += seconds(3_600);
    scene.act(Session::wake);
    scene.act(|it, now| it.set_online(false, now));
    scene.act(|it, now| it.renewed(&[], false, now));

    assert_eq!(scene.said, []);
}

#[test]
fn the_call_goes_on_while_the_socket_is_away() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.set_online(false, now));
    scene.wait(seconds(60));
    assert_eq!(scene.session.connection(), Connection::Connected);

    // What was done meanwhile is said afterwards.
    scene.act(Session::toggle_mute);
    scene.act(Session::toggle_camera);
    assert_eq!(scene.published(), []);
    scene.act(|it, now| it.set_online(true, now));

    assert_eq!(scene.links, 1);
    assert_eq!(scene.published(), [Source::Camera]);
    assert!(scene.status().is_muted && scene.status().is_camera_on);
}

#[test]
fn an_engine_that_failed_is_told_everything_again() {
    let mut scene = Scene::sharing();
    scene.act(Session::toggle_camera);
    scene.forget();
    let before = scene.setup.clone();
    scene.setup = Setup::default();
    scene.act(Session::engine_ended);
    scene.wait(Duration::ZERO);

    assert_eq!(scene.setup, before);
    assert_eq!(scene.joins(), 1);
    assert_eq!(scene.session.connection(), Connection::Connected);
    let published = scene.published().into_iter().collect::<BTreeSet<_>>();
    let all = [Source::Microphone, Source::Camera, Source::Screen];
    assert_eq!(published, all.into());
    assert!(scene.session.is_sharing() && scene.session.is_camera_on());
}

// --- Muting ---

#[test]
fn muting_is_told_to_the_engine_and_to_everybody() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_mute);

    assert!(scene.setup.microphone.as_ref().unwrap().is_silenced);
    assert!(scene.status().is_muted);
    scene.act(Session::toggle_mute);
    assert!(!scene.setup.microphone.as_ref().unwrap().is_silenced);
    assert!(!scene.status().is_muted);
}

#[test]
fn who_hears_nobody_is_muted_and_unmuting_ends_both() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_deafen);
    assert!(scene.status().is_muted && scene.status().is_deafened);
    assert_eq!(scene.setup.speakers.as_ref().unwrap().volume, 0);

    scene.act(Session::toggle_mute);

    assert_eq!(scene.status(), &VoiceStatus::default());
    assert_eq!(scene.setup.speakers.as_ref().unwrap().volume, 100);
}

#[test]
fn no_microphone_is_opened_for_silence() {
    let mut scene = Scene::new();
    scene.act(Session::toggle_mute);
    scene.act(|it, now| it.join(VOICE, now));
    assert_eq!(scene.setup.microphone, None);
    assert_eq!(scene.published(), []);

    scene.act(Session::toggle_mute);

    assert_eq!(scene.published(), [Source::Microphone]);
}

#[test]
fn what_others_impose_silences_and_cannot_be_undone() {
    let mut scene = Scene::in_channel();
    let imposed = Imposed {
        is_muted: true,
        is_deafened: false,
    };
    let around = Surroundings {
        imposed,
        ..Surroundings::default()
    };
    scene.act(|it, now| it.set_surroundings(around, now));
    assert!(scene.status().is_muted);
    assert!(scene.setup.microphone.as_ref().unwrap().is_silenced);

    scene.act(Session::toggle_mute);
    assert!(!scene.session.is_muted());

    scene.act(|it, now| it.set_surroundings(Surroundings::default(), now));
    assert!(!scene.status().is_muted);
}

#[test]
fn a_key_that_is_held_opens_the_microphone() {
    let mut scene = Scene::in_channel();
    scene.change(|it| it.gate = true);
    assert!(scene.setup.microphone.as_ref().unwrap().gate.is_some());
    scene.act(|it, now| it.set_push_to_talk(true, now));
    assert!(scene.session.is_muted());
    assert_eq!(scene.setup.microphone.as_ref().unwrap().gate, None);

    scene.act(|it, now| it.hold_to_talk(true, now));
    assert!(!scene.setup.microphone.as_ref().unwrap().is_silenced);
    scene.act(|it, now| it.hold_to_talk(false, now));
    assert!(scene.setup.microphone.as_ref().unwrap().is_silenced);
}

// --- Devices ---

#[test]
fn without_a_microphone_others_are_heard() {
    let mut scene = Scene::new();
    scene.broken_microphone = Some(Problem::Denied);
    scene.act(|it, now| it.join(VOICE, now));

    assert_eq!(scene.notices, [Notice::NoMicrophone(Problem::Denied)]);
    assert!(scene.session.is_listener());
    assert_eq!(scene.session.connection(), Connection::Connected);
    assert_eq!(scene.published(), []);

    scene.broken_microphone = None;
    scene.act(Session::retry_microphone);

    assert!(!scene.session.is_listener());
    assert_eq!(scene.published(), [Source::Microphone]);
}

#[test]
fn the_microphone_of_the_system_replaces_one_that_is_gone() {
    let mut scene = Scene::in_channel();
    scene.change(|it| it.microphone = Some("usb".to_owned()));
    let turn = scene.setup.microphone.as_ref().unwrap().turn;
    scene.capture(CaptureNews::MicrophoneFailed {
        turn,
        problem: Problem::Missing,
    });

    assert_eq!(scene.choices, [Choice::DefaultMicrophone]);
    assert_eq!(scene.notices, [Notice::OtherMicrophone]);
    assert_eq!(scene.setup.microphone.as_ref().unwrap().device, None);
    // It goes on over the same connection.
    assert_eq!(scene.published(), []);
}

#[test]
fn the_last_microphone_that_is_gone_leaves_a_listener() {
    let mut scene = Scene::in_channel();
    let turn = scene.setup.microphone.as_ref().unwrap().turn;
    scene.capture(CaptureNews::MicrophoneFailed {
        turn,
        problem: Problem::Missing,
    });

    assert_eq!(scene.notices, [Notice::MicrophoneLost(Problem::Missing)]);
    assert!(scene.session.is_listener());
    let unpublish = MediaRequest::Unpublish {
        source: Source::Microphone,
    };
    assert_eq!(scene.asked, [unpublish]);
}

#[test]
fn a_call_that_lost_its_microphone_uses_the_next_one() {
    let mut scene = Scene::in_channel();
    let plug = |ids: &[&str]| {
        let device = |id: &&str| Device {
            id: (*id).to_owned(),
            name: String::new(),
        };
        EngineNews::Devices(Devices {
            microphones: ids.iter().map(device).collect(),
            ..Devices::default()
        })
    };
    scene.act(|it, now| it.heard(plug(&["usb"]), now));
    let turn = scene.setup.microphone.as_ref().unwrap().turn;
    scene.capture(CaptureNews::MicrophoneFailed {
        turn,
        problem: Problem::Missing,
    });

    // The list from before it was gone.
    scene.act(|it, now| it.heard(plug(&["usb"]), now));
    assert!(scene.session.is_listener());
    scene.act(|it, now| it.heard(plug(&[]), now));
    assert!(scene.session.is_listener());

    scene.act(|it, now| it.heard(plug(&["usb"]), now));
    assert!(!scene.session.is_listener());
    assert_eq!(scene.notices, [Notice::MicrophoneLost(Problem::Missing)]);
}

#[test]
fn a_microphone_that_is_forbidden_stays_so_with_a_new_one() {
    let mut scene = Scene::in_channel();
    let turn = scene.setup.microphone.as_ref().unwrap().turn;
    scene.capture(CaptureNews::MicrophoneFailed {
        turn,
        problem: Problem::Denied,
    });

    let there = Devices {
        microphones: vec![Device {
            id: "usb".to_owned(),
            name: String::new(),
        }],
        ..Devices::default()
    };
    scene.act(|it, now| it.heard(EngineNews::Devices(there), now));

    assert!(scene.session.is_listener());
}

#[test]
fn a_camera_is_on_once_it_has_a_picture() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    assert!(scene.session.is_camera_on() && scene.status().is_camera_on);
    assert_eq!(scene.published(), [Source::Camera]);

    scene.act(Session::toggle_camera);

    assert_eq!(scene.setup.camera, None);
    assert!(!scene.status().is_camera_on);
}

#[test]
fn a_camera_that_does_not_open_stays_off() {
    let mut scene = Scene::in_channel();
    scene.broken_camera = Some((None, Problem::Busy));
    scene.act(Session::toggle_camera);

    assert_eq!(scene.notices, [Notice::NoCamera(Problem::Busy)]);
    assert!(!scene.session.is_camera_on());
    assert_eq!(scene.setup.camera, None);
    assert_eq!(scene.published(), []);
}

#[test]
fn a_warm_device_sends_less_until_it_is_well_again() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    scene.tuned.clear();
    scene.act(|it, now| it.set_effort(Effort::Spare, now));
    scene.act(|it, now| it.set_effort(Effort::Spare, now));
    scene.act(|it, now| it.set_effort(Effort::Full, now));

    let rates = scene.tuned.iter().map(|(source, layers)| {
        let full = layers.last().unwrap();
        (*source, full.max_framerate)
    });
    let rates: Vec<_> = rates.collect();
    assert_eq!(
        rates,
        [(Source::Camera, Some(20)), (Source::Camera, Some(30))]
    );
    assert_eq!(scene.published(), [Source::Camera]);
}

#[test]
fn another_camera_goes_on_with_the_same_picture_for_the_others() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    scene.change(|it| it.camera = Some("other".to_owned()));

    assert_eq!(
        scene.setup.camera.as_ref().unwrap().device.as_deref(),
        Some("other")
    );
    assert_eq!(scene.published(), [Source::Camera]);
}

#[test]
fn the_camera_goes_back_to_the_one_that_works() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    scene.broken_camera = Some((Some("other".to_owned()), Problem::Failed));
    scene.change(|it| it.camera = Some("other".to_owned()));

    assert_eq!(scene.choices, [Choice::Camera(None)]);
    assert_eq!(scene.notices, [Notice::CameraNotSwitched]);
    assert_eq!(scene.setup.camera.as_ref().unwrap().device, None);
    assert!(scene.session.is_camera_on());
}

#[test]
fn a_camera_that_is_unplugged_turns_off() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    let turn = scene.setup.camera.as_ref().unwrap().turn;
    scene.capture(CaptureNews::CameraFailed {
        turn,
        problem: Problem::Missing,
    });

    assert_eq!(scene.notices, [Notice::CameraLost(Problem::Missing)]);
    assert!(!scene.session.is_camera_on() && !scene.status().is_camera_on);
}

#[test]
fn a_camera_that_is_not_allowed_any_more_turns_off() {
    let mut scene = Scene::in_channel();
    scene.act(Session::toggle_camera);
    // The permission is gone when the media starts anew.
    scene.refuses = Some(Source::Camera);
    scene.ready(VOICE, Vec::new());

    assert!(!scene.session.is_camera_on() && !scene.status().is_camera_on);
    assert_eq!(scene.setup.camera, None);
}

#[test]
fn a_camera_is_tested_without_a_call_and_only_for_oneself() {
    let mut scene = Scene::new();
    scene.act(Session::test_camera);

    assert!(scene.session.is_testing_camera() && !scene.session.is_camera_on());
    assert!(scene.setup.camera.is_some());
    assert_eq!(scene.setup.microphone, None);
    assert_eq!(scene.said, []);

    scene.act(Session::stop_testing_camera);

    assert!(!scene.session.is_testing_camera());
    assert_eq!(scene.setup.camera, None);
}

#[test]
fn a_test_says_why_it_does_not_work() {
    let mut scene = Scene::new();
    scene.broken_camera = Some((None, Problem::Denied));
    scene.act(Session::test_camera);

    assert_eq!(scene.session.camera_problem(), Some(Problem::Denied));
    assert_eq!(scene.notices, []);
    assert!(!scene.session.is_testing_camera());

    scene.broken_camera = None;
    scene.act(Session::test_camera);

    assert_eq!(scene.session.camera_problem(), None);
}

#[test]
fn a_tested_camera_is_not_shown_until_it_is_turned_on() {
    let mut scene = Scene::in_channel();
    scene.act(Session::test_camera);
    assert!(!scene.session.is_camera_on());
    assert_eq!(scene.published(), []);
    let tested = scene.setup.camera.clone();

    scene.act(Session::toggle_camera);

    assert!(scene.session.is_camera_on() && scene.status().is_camera_on);
    assert_eq!(scene.published(), [Source::Camera]);
    // It is not opened again for that.
    assert_eq!(scene.setup.camera, tested);
}

#[test]
fn a_test_outlives_the_call() {
    let mut scene = Scene::in_channel();
    scene.act(Session::test_camera);
    scene.act(Session::leave);

    assert!(scene.session.is_testing_camera());
    assert!(scene.setup.camera.is_some());
    assert_eq!(scene.setup.speakers, None);
}

#[test]
fn a_tested_camera_changes_with_the_choice() {
    let mut scene = Scene::new();
    scene.act(Session::test_camera);
    scene.broken_camera = Some((Some("other".to_owned()), Problem::Failed));
    scene.change(|it| it.camera = Some("other".to_owned()));

    assert_eq!(scene.session.camera_problem(), Some(Problem::Failed));
    assert_eq!(scene.choices, []);
}

// --- Sharing ---

#[test]
fn nobody_sees_a_share_before_it_starts() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.stage_screen(Some("screen:0".to_owned()), now));
    assert_eq!(scene.session.screen_size(), Some(FULL_HD));
    assert_eq!(scene.published(), []);
    assert!(!scene.session.is_sharing());

    scene.act(Session::start_sharing);

    assert_eq!(scene.published(), [Source::Screen]);
    assert!(scene.status().is_screen_sharing);
}

#[test]
fn a_share_that_was_not_started_leaves_nothing() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.stage_screen(None, now));
    scene.act(Session::unstage_screen);

    assert_eq!(scene.setup.screen, None);
    assert_eq!(scene.asked, []);
}

#[test]
fn sound_can_be_added_to_a_share_and_taken_away() {
    let mut scene = Scene::sharing();
    assert_eq!(scene.session.screen_sound(), SoundState::Off);
    scene.change(|it| it.screen.share_audio = true);
    assert_eq!(scene.session.screen_sound(), SoundState::On);
    assert_eq!(scene.published(), [Source::Screen, Source::ScreenAudio]);

    scene.change(|it| it.screen.share_audio = false);

    assert_eq!(scene.session.screen_sound(), SoundState::Off);
    assert!(!scene.setup.screen.as_ref().unwrap().has_sound);
}

#[test]
fn a_share_goes_on_without_a_sound_that_cannot_be_captured() {
    let mut scene = Scene::sharing();
    scene.is_sound_broken = true;
    scene.change(|it| it.screen.share_audio = true);

    assert_eq!(scene.notices, [Notice::NoSound]);
    assert_eq!(scene.choices, [Choice::NoSound]);
    assert_eq!(scene.session.screen_sound(), SoundState::Off);
    assert!(scene.session.is_sharing());
}

#[test]
fn another_codec_is_the_same_share_sent_anew() {
    let mut scene = Scene::sharing();
    scene.change(|it| it.screen.fps = Some(30));
    assert_eq!(scene.published(), [Source::Screen]);

    scene.change(|it| it.screen.codec = ScreenCodec::Vp9);

    assert_eq!(scene.published(), [Source::Screen; 2]);
    assert!(scene.session.is_sharing());
}

#[test]
fn a_share_is_h265_until_somebody_who_watches_cannot_play_it() {
    let mut scene = Scene::sharing_with(vec![Codec::H264, Codec::H265]);
    assert_eq!(scene.codecs, [Codec::H265]);

    scene.media(
        VOICE,
        MediaEvent::Unplayable {
            source: Source::Screen,
        },
    );
    assert_eq!(scene.codecs, [Codec::H265, Codec::H264]);

    // A second person without it changes nothing, and neither does a new quality.
    scene.media(
        VOICE,
        MediaEvent::Unplayable {
            source: Source::Screen,
        },
    );
    scene.change(|it| it.screen.fps = Some(30));
    assert_eq!(scene.codecs, [Codec::H265, Codec::H264]);
    assert!(scene.session.is_sharing());
}

#[test]
fn the_next_share_is_h265_again() {
    let mut scene = Scene::sharing_with(vec![Codec::H264, Codec::H265]);
    scene.media(
        VOICE,
        MediaEvent::Unplayable {
            source: Source::Screen,
        },
    );

    scene.act(Session::stop_sharing);
    scene.act(|it, now| it.stage_screen(Some("screen:0".to_owned()), now));
    scene.act(Session::start_sharing);

    assert_eq!(scene.codecs, [Codec::H265, Codec::H264, Codec::H265]);
}

#[test]
fn a_computer_that_does_not_encode_h265_shares_with_h264() {
    let mut scene = Scene::sharing_with(vec![Codec::Vp8, Codec::Vp9, Codec::H264]);
    scene.media(
        VOICE,
        MediaEvent::Unplayable {
            source: Source::Screen,
        },
    );

    assert_eq!(scene.codecs, [Codec::H264]);
}

#[test]
fn closing_the_shared_window_ends_the_share_without_a_word() {
    let mut scene = Scene::sharing();
    let turn = scene.setup.screen.as_ref().unwrap().turn;
    scene.capture(CaptureNews::ScreenFailed {
        turn,
        problem: Problem::Missing,
    });

    assert_eq!(scene.notices, []);
    assert!(!scene.session.is_sharing() && !scene.status().is_screen_sharing);
}

#[test]
fn somebody_who_shares_nothing_after_all_hears_nothing_about_it() {
    let mut scene = Scene::in_channel();
    scene.is_screen_awaited = true;
    scene.act(|it, now| it.stage_screen(None, now));
    scene.act(Session::start_sharing);
    assert!(scene.session.is_share_starting());
    assert_eq!(scene.published(), []);

    let turn = scene.setup.screen.as_ref().unwrap().turn;
    scene.capture(CaptureNews::ScreenFailed {
        turn,
        problem: Problem::Cancelled,
    });

    assert_eq!(scene.notices, []);
    assert!(!scene.session.is_share_starting() && !scene.session.is_sharing());
}

#[test]
fn a_computer_that_cannot_keep_up_shares_fewer_pictures() {
    let mut scene = Scene::sharing();
    let counters = Counters {
        is_share_overloaded: Some(true),
        ..Counters::default()
    };
    for _ in 0..7 {
        scene.now += seconds(1);
        scene.act(|it, now| it.heard(EngineNews::Counters(1, counters), now));
    }

    let capture = scene.setup.screen.as_ref().unwrap().capture;
    assert_eq!((capture.size, capture.framerate), (Some((1280, 720)), 60));
    assert_eq!(scene.session.most_framerate(), Some(60));

    // What somebody asks for counts again at once.
    scene.change(|it| it.screen.height = Some(Resolution::Lines(1080)));
    let capture = scene.setup.screen.as_ref().unwrap().capture;
    assert_eq!((capture.size, capture.framerate), (Some((1920, 1080)), 60));
    assert_eq!(scene.session.most_framerate(), None);
}

#[test]
fn a_share_gets_smaller_when_its_encoder_takes_long_beside_a_game() {
    let size_after = |is_beside_game: bool| {
        let mut scene = Scene::sharing();
        scene.act(|it, _| it.set_beside_game(is_beside_game));
        let mut counters = Counters {
            is_share_overloaded: Some(false),
            ..Counters::default()
        };
        for _ in 0..20 {
            scene.now += seconds(1);
            counters.share_pictures += 60;
            counters.share_encode_ms += 60 * 14;
            scene.act(|it, now| it.heard(EngineNews::Counters(1, counters), now));
        }
        scene.setup.screen.as_ref().unwrap().capture.size
    };

    assert_eq!(size_after(false), Some((1920, 1080)));
    assert_eq!(size_after(true), Some((1280, 720)));
}

#[test]
fn a_share_gets_smaller_on_a_narrow_upload() {
    let mut scene = Scene::sharing();
    let mut counters = Counters {
        is_share_overloaded: Some(false),
        upload_kbps: Some(4_000),
        ..Counters::default()
    };
    for _ in 0..20 {
        scene.now += seconds(1);
        counters.picture_bytes += 3_800 * 1000 / 8;
        scene.act(|it, now| it.heard(EngineNews::Counters(1, counters), now));
    }

    let capture = scene.setup.screen.as_ref().unwrap().capture;
    assert_eq!(capture.size, Some((1280, 720)));
    assert_eq!(scene.published(), [Source::Screen]);
}

#[test]
fn a_share_of_which_hardly_anything_comes_through_gets_smaller_at_once() {
    let size_after = |given: u64, shown: u64| {
        let mut scene = Scene::sharing();
        let mut counters = Counters {
            is_share_overloaded: Some(false),
            ..Counters::default()
        };
        for _ in 0..7 {
            scene.now += seconds(1);
            counters.share_given += given;
            counters.share_shown += shown;
            scene.act(|it, now| it.heard(EngineNews::Counters(1, counters), now));
        }
        scene.setup.screen.as_ref().unwrap().capture.size
    };

    assert_eq!(size_after(60, 58), Some((1920, 1080)));
    assert_eq!(size_after(60, 5), Some((1280, 720)));
    // A screen on which nothing happens, and one that nobody watches.
    assert_eq!(size_after(2, 1), Some((1920, 1080)));
    assert_eq!(size_after(60, 0), Some((1920, 1080)));
}

#[test]
fn who_watches_is_known_until_the_share_ends() {
    let mut scene = Scene::sharing();
    scene.media(
        VOICE,
        MediaEvent::Watched {
            source: Source::Screen,
            by: vec![BOB],
        },
    );
    assert!(scene.session.watchers().unwrap().contains(&BOB));

    scene.act(Session::stop_sharing);

    assert!(scene.session.watchers().unwrap().is_empty());
}

// --- Others ---

#[test]
fn the_share_of_somebody_who_leaves_is_forgotten() {
    let mut scene = Scene::in_channel();
    let with_bob = Surroundings {
        people: BTreeSet::from([ME, BOB]),
        ..Surroundings::default()
    };
    scene.act(|it, now| it.set_surroundings(with_bob, now));
    scene.media(
        VOICE,
        MediaEvent::TrackAdded {
            track: track(Source::Screen),
        },
    );
    scene.act(|it, now| it.watch_share(BOB, true, now));
    scene.act(|it, _| it.set_share_volume(BOB, 30, true));
    assert!(scene.session.shares(BOB) && scene.session.watches(BOB));
    assert_eq!(scene.setup.speakers.as_ref().unwrap().shares[&BOB], 30);

    let removed = MediaEvent::TrackRemoved {
        track: track(Source::Screen).track,
    };
    scene.media(VOICE, removed);
    assert!(scene.session.shares(BOB));
    scene.wait(seconds(10));

    assert!(!scene.session.shares(BOB) && !scene.session.watches(BOB));
    assert_eq!(scene.session.share_volume(BOB), (100, true));
}

#[test]
fn somebody_can_be_silenced_until_the_call_ends() {
    let mut scene = Scene::in_channel();
    scene.change(|it| {
        it.volumes.insert(BOB, 150);
    });
    let heard = |scene: &Scene| scene.setup.speakers.as_ref().unwrap().voices[&BOB];
    assert_eq!(heard(&scene), 150);
    scene.act(|it, _| it.silence(BOB, true));
    assert_eq!(heard(&scene), 0);

    scene.act(Session::leave);
    scene.act(|it, now| it.join(VOICE, now));

    assert_eq!(heard(&scene), 150);
}

#[rstest]
#[case::fast(Some(40), 0, Quality::Excellent)]
#[case::far_away(Some(200), 0, Quality::Good)]
#[case::losing_much(Some(40), 10, Quality::Poor)]
#[case::not_measured(None, 0, Quality::Unknown)]
fn the_connection_is_judged_by_its_delay_and_loss(
    #[case] round_trip_ms: Option<u32>,
    #[case] lost: u64,
    #[case] quality: Quality,
) {
    let mut scene = Scene::in_channel();
    for turn in 0..2 {
        let counters = Counters {
            round_trip_ms,
            received: turn * 90,
            lost: turn * lost,
            ..Counters::default()
        };
        scene.act(|it, now| it.heard(EngineNews::Counters(1, counters), now));
        scene.wait(seconds(5));
    }

    assert_eq!(scene.session.quality(), quality);
}

// --- Direct calls ---

#[test]
fn a_call_rings_until_somebody_answers() {
    let mut scene = Scene::new();
    scene.gives_seats = false;
    assert!(scene.session.can_call(DIRECT, false));
    scene.act(|it, _| it.call(DIRECT, true));
    assert!(scene.session.is_busy());
    assert!(!scene.session.can_call(DIRECT, false));

    scene.told(&ServerEvent::DmCallAccepted {
        dm_channel_id: DIRECT,
        answered_by_user_id: BOB,
    });
    scene.room = Some(DIRECT);
    scene.ready(DIRECT, Vec::new());

    let start = ClientEvent::DmCallStart {
        dm_channel_id: DIRECT,
    };
    assert_eq!(scene.said, [start]);
    assert_eq!(scene.session.ringing(), None);
    assert!(scene.session.is_camera_on(), "it was a video call");
}

#[rstest]
#[case::rejected(ServerEvent::DmCallRejected { dm_channel_id: DIRECT })]
#[case::ended(ServerEvent::DmCallEnded { dm_channel_id: DIRECT })]
fn a_call_nobody_takes_ends(#[case] event: ServerEvent) {
    let mut scene = Scene::new();
    scene.act(|it, _| it.call(DIRECT, false));
    scene.told(&event);

    assert!(!scene.session.is_busy());
    assert!(scene.is_engine_resting);
}

#[test]
fn a_conversation_can_be_called_again_once_the_end_is_known() {
    let mut scene = Scene::in_direct_call();
    scene.act(Session::leave);
    let end = ClientEvent::DmCallEnd {
        dm_channel_id: DIRECT,
    };
    assert_eq!(scene.said, [end]);
    assert_eq!(scene.pings, 1);
    assert!(!scene.session.can_call(DIRECT, false));

    scene.told(&ServerEvent::Pong);

    assert!(scene.session.can_call(DIRECT, false));
}

#[test]
fn the_end_of_another_direct_call_is_not_the_end_of_this_one() {
    let mut scene = Scene::in_channel();
    scene.told(&ServerEvent::DmCallEnded {
        dm_channel_id: DIRECT,
    });

    assert_eq!(scene.session.connection(), Connection::Connected);
}

#[test]
fn going_into_a_direct_call_leaves_the_channel() {
    let mut scene = Scene::in_channel();
    scene.act(|it, now| it.answer(DIRECT, false, now));

    assert_eq!(scene.moves, [(Some(VOICE), None)]);
    assert_eq!(
        scene.session.room(),
        Some(Room {
            id: DIRECT,
            is_direct: true
        })
    );
}

#[test]
fn a_network_that_changes_is_looked_at_anew() {
    let mut scene = Scene::in_channel();
    let state = LinkNews::State {
        direction: Direction::Send,
        state: ConnectionState::Connected,
    };
    scene.act(|it, now| it.heard(EngineNews::Link(1, state), now));
    scene.act(Session::network_changed);

    let restart = MediaRequest::Restart {
        direction: Direction::Send,
    };
    assert_eq!(scene.asked, [restart]);
}

#[test]
fn the_usual_gate_is_within_its_range() {
    let threshold = CallSettings::default().gate_threshold_db;

    assert!((GATE_RANGE.0..=GATE_RANGE.1).contains(&threshold));
}

#[test]
fn what_was_switched_the_last_time_is_so_again() {
    let mut scene = Scene::new();

    scene.session.restore(false, true, Duration::ZERO);
    assert!(scene.session.is_muted());
    assert!(scene.session.is_deafened());

    scene.session.restore(true, false, Duration::ZERO);
    assert!(scene.session.is_muted());
    assert!(!scene.session.is_deafened());
}

#[test]
fn the_own_voice_is_seen_while_a_call_lasts() {
    let mut scene = Scene::in_channel();
    scene.session.heard(
        EngineNews::Speaking {
            own: true,
            others: vec![BOB],
        },
        scene.now,
    );
    assert!(scene.session.is_speaking());

    scene.session.leave(scene.now);
    assert!(!scene.session.is_speaking());
}

fn direct_calls() -> Vec<ActiveCall> {
    vec![ActiveCall {
        dm_channel_id: DIRECT,
        caller_id: BOB,
        participants: vec![BOB],
        started_at: 0,
        state: CallState::Active,
        waiting_until: None,
    }]
}
