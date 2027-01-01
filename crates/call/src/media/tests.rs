use std::{collections::BTreeSet, time::Duration};

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::{Direction, MediaEvent, MediaRequest, Source, Track};

use super::{Ended, Media, MediaAction, MediaState};
use crate::engine::{Codec, ConnectionState, Keep, Layer, Link, LinkNews, LinkOrder, Outgoing};

const ALICE: UserId = UserId::new(7);

/// A call with a server and an engine that do what they are asked, unless told otherwise.
struct Scene {
    media: Media,
    now: Duration,
    link: Link,
    /// Every question that reached the server.
    asked: Vec<MediaRequest>,
    /// Everything the engine was told.
    orders: Vec<LinkOrder>,
    /// Everything else that was to be done.
    other: Vec<MediaAction>,
    start_overs: usize,
    /// Kinds of questions the server refuses, and those that it never answers.
    refused: BTreeSet<&'static str>,
    ignored: BTreeSet<&'static str>,
    is_online: bool,
    can_restart: bool,
    can_encode: bool,
    /// Questions that wait for the socket.
    unsent: Vec<(u32, MediaRequest)>,
    tickets: Vec<(u32, Source, u32)>,
    last_track: u32,
}

fn kind(request: &MediaRequest) -> &'static str {
    match request {
        MediaRequest::Listen { .. } => "listen",
        MediaRequest::Connect { .. } => "connect",
        MediaRequest::Restart { .. } => "restart",
        MediaRequest::Publish { .. } => "publish",
        MediaRequest::Pause { .. } => "pause",
        MediaRequest::Unpublish { .. } => "unpublish",
        MediaRequest::Watch { .. } => "watch",
        MediaRequest::Drawing { .. } => "drawing",
        MediaRequest::Unwatch { .. } => "unwatch",
    }
}

impl Scene {
    fn new() -> Self {
        Self {
            media: Media::default(),
            now: Duration::ZERO,
            link: 0,
            asked: Vec::new(),
            orders: Vec::new(),
            other: Vec::new(),
            start_overs: 0,
            refused: BTreeSet::new(),
            ignored: BTreeSet::new(),
            is_online: true,
            can_restart: true,
            can_encode: true,
            unsent: Vec::new(),
            tickets: Vec::new(),
            last_track: 0,
        }
    }

    fn connected(tracks: &[Track]) -> Self {
        let mut scene = Self::new();
        scene.ready(tracks);
        scene
    }

    fn ready(&mut self, tracks: &[Track]) {
        self.told(MediaEvent::Ready {
            rtp_capabilities: json!({}),
            send: json!({}),
            receive: json!({}),
            tracks: tracks.to_vec(),
        });
    }

    fn told(&mut self, event: MediaEvent) {
        self.media.told(event, self.now);
        self.settle();
    }

    fn heard(&mut self, news: LinkNews) {
        self.media.heard(self.link, news, self.now);
        self.settle();
    }

    fn becomes(&mut self, direction: Direction, state: ConnectionState) {
        self.heard(LinkNews::State { direction, state });
    }

    fn receiving(&mut self, track: &str) {
        self.told(MediaEvent::Receiving {
            track: track.to_owned(),
            id: format!("{track}-here"),
            rtp_parameters: json!({}),
        });
    }

    fn wanted(&mut self, source: Source, size: Option<u8>) {
        self.told(MediaEvent::Wanted { source, size });
    }

    fn publish(&mut self, source: Source, outgoing: Outgoing) {
        self.media.publish(source, outgoing);
        self.settle();
    }

    fn watch(&mut self, size: Option<u32>) {
        self.media.watch(ALICE, Source::Camera, size, self.now);
        self.settle();
    }

    fn mute(&mut self, is_muted: bool) {
        self.media.set_muted(is_muted, self.now);
        self.settle();
    }

    fn set_online(&mut self, is_online: bool) {
        self.is_online = is_online;
        self.media.set_online(is_online, self.now);
        for (id, request) in std::mem::take(&mut self.unsent) {
            self.serve(id, request);
        }
        self.settle();
    }

    /// Lets time pass.
    fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while let Some(at) = self.media.next_timer().filter(|at| *at <= end) {
            self.now = self.now.max(at);
            self.media.wake(self.now);
            self.settle();
        }
        self.now = end;
    }

    /// Lets the server and the engine do what they were asked.
    fn settle(&mut self) {
        while let Some(action) = self.media.next_action() {
            match action {
                MediaAction::Ask { id, request } => self.serve(id, request),
                MediaAction::StartOver => self.start_overs += 1,
                MediaAction::Order { link, order } => self.obey(link, order),
                other => self.other.push(other),
            }
        }
    }

    fn serve(&mut self, id: u32, request: MediaRequest) {
        if !self.is_online {
            self.unsent.push((id, request));
            return;
        }
        let kind = kind(&request);
        self.asked.push(request);
        if self.ignored.contains(kind) {
            return;
        }
        let is_refused = self.refused.contains(kind);
        self.last_track += 1;
        let answer = MediaEvent::Answer {
            id,
            data: (!is_refused).then(|| json!({ "track": format!("own-{}", self.last_track) })),
            error: is_refused.then(|| "not allowed".to_owned()),
        };
        self.media.told(answer, self.now);
    }

    fn obey(&mut self, link: Link, order: LinkOrder) {
        self.link = link;
        self.orders.push(order.clone());
        let news = match order {
            LinkOrder::Open { .. } => LinkNews::Opened {
                capabilities: json!({ "codecs": [] }),
                sends: Vec::new(),
            },
            LinkOrder::Send { source, turn, .. } if !self.can_encode => LinkNews::NotSent {
                source,
                turn,
                error: "no such codec".to_owned(),
            },
            LinkOrder::Send { source, turn, .. } => {
                let ticket = u32::try_from(self.orders.len()).unwrap();
                self.tickets.push((ticket, source, turn));
                LinkNews::Ask {
                    ticket,
                    request: MediaRequest::Publish {
                        source,
                        rtp_parameters: Value::Null,
                        sizes: Vec::new(),
                    },
                }
            }
            LinkOrder::Answer { ticket, .. } => {
                let Some((source, turn)) = self.asked_with(ticket) else {
                    return;
                };
                self.media.heard(
                    link,
                    LinkNews::State {
                        direction: Direction::Send,
                        state: ConnectionState::Connected,
                    },
                    self.now,
                );
                LinkNews::Sent { source, turn }
            }
            LinkOrder::NoAnswer { ticket } => {
                let Some((source, turn)) = self.asked_with(ticket) else {
                    return;
                };
                LinkNews::NotSent {
                    source,
                    turn,
                    error: "not taken".to_owned(),
                }
            }
            LinkOrder::Restart { direction, .. } => {
                let restarted = LinkNews::Restarted {
                    direction,
                    is_begun: true,
                };
                self.media.heard(link, restarted, self.now);
                if !self.can_restart {
                    return;
                }
                LinkNews::State {
                    direction,
                    state: ConnectionState::Connected,
                }
            }
            LinkOrder::Receive { track, .. } => {
                let state = LinkNews::State {
                    direction: Direction::Receive,
                    state: ConnectionState::Connected,
                };
                self.media.heard(link, state, self.now);
                LinkNews::Received { track }
            }
            LinkOrder::Close
            | LinkOrder::Tune { .. }
            | LinkOrder::Stop { .. }
            | LinkOrder::Forget { .. } => return,
        };
        self.media.heard(link, news, self.now);
    }

    /// What the engine asked about with a ticket.
    fn asked_with(&mut self, ticket: u32) -> Option<(Source, u32)> {
        let place = self.tickets.iter().position(|it| it.0 == ticket)?;
        let (_, source, turn) = self.tickets.remove(place);
        Some((source, turn))
    }

    fn asked(&self, what: &str) -> Vec<&MediaRequest> {
        self.asked.iter().filter(|it| kind(it) == what).collect()
    }

    /// What was sent, in order, since a number of orders.
    fn sent(&self) -> Vec<Source> {
        let sources = self.orders.iter().filter_map(|order| match order {
            LinkOrder::Send { source, .. } => Some(*source),
            _ => None,
        });
        sources.collect()
    }

    /// The largest layer that is encoded.
    fn largest(&self, of: Source) -> Option<u8> {
        let tuned = self.orders.iter().rev().find_map(|order| match order {
            LinkOrder::Tune {
                source, largest, ..
            } if *source == of => Some(*largest),
            _ => None,
        });
        tuned.expect("it was tuned")
    }

    fn ended(&self) -> Vec<(Source, Ended)> {
        let ended = self.other.iter().filter_map(|action| match action {
            MediaAction::Ended { source, why } => Some((*source, *why)),
            _ => None,
        });
        ended.collect()
    }
}

fn speech() -> Outgoing {
    Outgoing {
        layers: vec![Layer::sound(48_000)],
        sizes: Vec::new(),
        codec: None,
        is_stereo: false,
        keep: Keep::Balanced,
    }
}

fn picture() -> Outgoing {
    Outgoing {
        layers: vec![Layer::sound(100_000); 3],
        sizes: vec![320, 640, 1280],
        codec: Some(Codec::Vp8),
        ..speech()
    }
}

fn track(id: &str, source: Source) -> Track {
    Track {
        track: id.to_owned(),
        user_id: ALICE,
        source,
    }
}

fn camera() -> Track {
    track("cam", Source::Camera)
}

fn microphone() -> Track {
    track("mic", Source::Microphone)
}

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[test]
fn it_is_connected_once_the_server_knows_what_it_can_play() {
    let scene = Scene::connected(&[]);

    assert_eq!(scene.asked("listen").len(), 1);
    assert_eq!(scene.media.state(), MediaState::Connected);
}

#[test]
fn what_was_published_before_there_was_a_connection_goes_out_with_it() {
    let mut scene = Scene::new();
    scene.publish(Source::Microphone, speech());
    assert_eq!(scene.sent(), []);

    scene.ready(&[]);

    assert_eq!(scene.sent(), [Source::Microphone]);
}

#[test]
fn every_voice_is_played_and_only_what_is_watched_is_drawn() {
    let mut scene = Scene::connected(&[microphone(), camera()]);
    scene.receiving("mic");
    assert_eq!(scene.asked("watch"), [] as [&MediaRequest; 0]);
    assert!(scene.media.tracks().any(|it| it.is_here));

    scene.watch(Some(640));
    scene.receiving("cam");

    let watch = MediaRequest::Watch {
        track: "cam".to_owned(),
        size: 640,
    };
    let drawing = MediaRequest::Drawing {
        track: "cam".to_owned(),
    };
    assert_eq!(scene.asked("watch"), [&watch]);
    assert_eq!(scene.asked("drawing"), [&drawing]);
}

#[test]
fn another_size_of_a_picture_needs_no_new_decoder() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(320));
    scene.receiving("cam");
    scene.watch(Some(1280));

    let received = scene.orders.iter();
    let received = received.filter(|it| matches!(it, LinkOrder::Receive { .. }));
    assert_eq!(scene.asked("watch").len(), 2);
    assert_eq!(received.count(), 1);
}

#[test]
fn a_picture_that_is_not_watched_any_more_stops() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(320));
    scene.receiving("cam");
    scene.watch(None);

    assert_eq!(scene.asked("unwatch").len(), 1);
    assert!(scene.media.tracks().all(|it| !it.is_here));
    assert!(scene.orders.contains(&LinkOrder::Forget {
        track: "cam".to_owned()
    }));
}

#[test]
fn what_is_unwatched_before_it_arrives_is_not_played() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(320));
    scene.watch(None);
    scene.receiving("cam");

    let mut orders = scene.orders.iter();
    assert!(!orders.any(|it| matches!(it, LinkOrder::Receive { .. })));
}

#[test]
fn the_next_picture_of_a_camera_that_started_again_is_watched() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(320));
    scene.told(MediaEvent::TrackRemoved {
        track: "cam".to_owned(),
    });
    scene.told(MediaEvent::TrackAdded {
        track: track("cam-2", Source::Camera),
    });

    let watch = MediaRequest::Watch {
        track: "cam-2".to_owned(),
        size: 320,
    };
    assert_eq!(scene.asked("watch").last(), Some(&&watch));
}

#[test]
fn watching_is_tried_a_few_times_and_not_for_ever() {
    let mut scene = Scene::connected(&[camera()]);
    scene.refused.insert("watch");
    scene.watch(Some(320));
    scene.wait(seconds(60));

    assert_eq!(scene.asked("watch").len(), 3);
}

#[test]
fn only_wanted_sizes_are_encoded_more_at_once_and_less_after_a_while() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    scene.wanted(Source::Camera, Some(0));
    assert_eq!(scene.largest(Source::Camera), Some(2));

    scene.wait(seconds(3));
    assert_eq!(scene.largest(Source::Camera), Some(0));

    scene.wanted(Source::Camera, Some(2));
    assert_eq!(scene.largest(Source::Camera), Some(2));
}

#[test]
fn nothing_is_encoded_while_nobody_looks() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    scene.wanted(Source::Camera, None);
    scene.wait(seconds(3));

    assert_eq!(scene.largest(Source::Camera), None);
}

#[test]
fn a_look_away_for_a_moment_stops_no_encoder() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    scene.wanted(Source::Camera, None);
    scene.wait(seconds(2));
    scene.wanted(Source::Camera, Some(2));
    scene.wait(seconds(10));

    assert_eq!(scene.largest(Source::Camera), Some(2));
}

#[test]
fn another_quality_is_not_sent_anew() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    let layers = vec![Layer::sound(1), Layer::sound(2), Layer::sound(3)];
    scene
        .media
        .set_quality(Source::Camera, layers.clone(), Keep::Rate);
    scene.settle();

    let tune = LinkOrder::Tune {
        source: Source::Camera,
        layers,
        largest: Some(2),
        keep: Keep::Rate,
    };
    assert_eq!(scene.orders.last(), Some(&tune));
    assert_eq!(scene.asked("publish").len(), 1);
}

#[test]
fn what_the_server_refuses_ends_and_is_not_tried_again() {
    let mut scene = Scene::connected(&[]);
    scene.refused.insert("publish");
    scene.publish(Source::Camera, picture());
    scene.refused.clear();
    scene.ready(&[]);

    assert_eq!(scene.ended(), [(Source::Camera, Ended::Refused)]);
    assert!(!scene.media.sends(Source::Camera));
    assert_eq!(scene.sent(), [Source::Camera]);
}

#[test]
fn what_the_engine_cannot_send_ends() {
    let mut scene = Scene::connected(&[]);
    scene.can_encode = false;
    scene.publish(Source::Screen, picture());

    assert_eq!(scene.ended(), [(Source::Screen, Ended::Failed)]);
    assert_eq!(scene.start_overs, 0);
}

#[test]
fn a_picture_that_is_not_allowed_any_more_ends() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    let own = format!("own-{}", scene.last_track);
    scene.told(MediaEvent::TrackRemoved { track: own });

    assert_eq!(scene.ended(), [(Source::Camera, Ended::Refused)]);
}

#[test]
fn the_end_of_a_replaced_picture_is_not_the_end_of_the_new_one() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Screen, picture());
    let old = format!("own-{}", scene.last_track);
    scene.publish(Source::Screen, picture());
    scene.told(MediaEvent::TrackRemoved { track: old });

    assert_eq!(scene.ended(), []);
    assert!(scene.media.sends(Source::Screen));
}

#[test]
fn silence_stops_being_sent_after_a_while_and_talking_starts_at_once() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Microphone, speech());
    scene.mute(true);
    scene.wait(Duration::from_millis(1_900));
    assert_eq!(scene.largest(Source::Microphone), Some(0));

    scene.wait(Duration::from_millis(200));
    assert_eq!(scene.largest(Source::Microphone), None);

    scene.mute(false);
    assert_eq!(scene.largest(Source::Microphone), Some(0));
}

#[test]
fn a_microphone_that_comes_while_muted_is_not_encoded() {
    let mut scene = Scene::new();
    scene.mute(true);
    scene.wait(seconds(5));
    scene.publish(Source::Microphone, speech());
    scene.ready(&[]);

    assert_eq!(scene.largest(Source::Microphone), None);
}

#[test]
fn a_broken_connection_is_repaired_and_not_replaced() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Microphone, speech());
    scene.becomes(Direction::Send, ConnectionState::Disconnected);
    assert_eq!(scene.media.state(), MediaState::Reconnecting);

    scene.wait(seconds(1));

    let restart = MediaRequest::Restart {
        direction: Direction::Send,
    };
    assert_eq!(scene.asked("restart"), [&restart]);
    assert_eq!(scene.media.state(), MediaState::Connected);
    assert_eq!(scene.start_overs, 0);
}

#[test]
fn a_short_gap_is_left_alone() {
    let mut scene = Scene::connected(&[]);
    scene.becomes(Direction::Send, ConnectionState::Disconnected);
    scene.wait(Duration::from_millis(500));
    scene.becomes(Direction::Send, ConnectionState::Connected);
    scene.wait(seconds(5));

    assert_eq!(scene.asked("restart"), [] as [&MediaRequest; 0]);
}

#[test]
fn a_repair_waits_for_the_socket() {
    let mut scene = Scene::connected(&[]);
    scene.set_online(false);
    scene.becomes(Direction::Send, ConnectionState::Failed);
    scene.wait(seconds(30));
    assert_eq!(scene.start_overs, 0);

    scene.set_online(true);

    assert_eq!(scene.media.state(), MediaState::Connected);
}

#[test]
fn a_new_start_is_asked_for_when_repairing_does_not_help() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Microphone, speech());
    scene.can_restart = false;
    scene.becomes(Direction::Send, ConnectionState::Failed);
    scene.wait(seconds(17));
    assert_eq!(scene.asked("restart").len(), 4);
    assert!(scene.start_overs > 0);

    scene.ready(&[]);

    assert_eq!(scene.media.state(), MediaState::Connected);
    assert!(scene.orders.contains(&LinkOrder::Close));
    assert_eq!(scene.sent(), [Source::Microphone; 2]);
}

#[test]
fn a_new_start_that_does_not_come_is_asked_for_ever_more_rarely() {
    let mut scene = Scene::connected(&[]);
    scene.can_restart = false;
    scene.becomes(Direction::Send, ConnectionState::Failed);
    scene.wait(seconds(16));
    assert_eq!(scene.start_overs, 1);

    // After 2, 5, 10, 30 and 30 seconds.
    scene.wait(seconds(77));
    assert_eq!(scene.start_overs, 6);
}

/// Starts, and the server refuses the connection. The new start comes at once when it is
/// asked for.
fn start_in_vain(scene: &mut Scene) {
    scene.ready(&[]);
    let request = MediaRequest::Connect {
        direction: Direction::Receive,
        dtls_parameters: json!({}),
    };
    scene.heard(LinkNews::Ask { ticket: 1, request });
}

#[test]
fn a_start_that_fails_again_and_again_is_asked_for_ever_more_rarely() {
    let mut scene = Scene::new();
    scene.refused.insert("connect");
    start_in_vain(&mut scene);
    let mut served = 0;

    for _ in 0..160 {
        scene.wait(Duration::from_millis(100));
        if scene.start_overs > served {
            served = scene.start_overs;
            start_in_vain(&mut scene);
        }
    }

    // At once, and after 2 and 5 seconds, not each time it fails.
    assert_eq!(scene.start_overs, 3);
}

#[test]
fn a_start_after_a_good_while_is_asked_for_at_once_again() {
    let mut scene = Scene::new();
    scene.refused.insert("connect");
    start_in_vain(&mut scene);
    scene.wait(Duration::ZERO);
    assert_eq!(scene.start_overs, 1);
    scene.ready(&[]);
    scene.wait(seconds(60));

    start_in_vain(&mut scene);
    scene.wait(Duration::ZERO);

    assert_eq!(scene.start_overs, 2);
}

#[test]
fn it_comes_back_by_itself_after_the_media_program_was_away() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(640));
    scene.publish(Source::Camera, picture());
    scene.told(MediaEvent::Unavailable);
    assert_eq!(scene.media.state(), MediaState::Unavailable);
    assert!(scene.media.sends(Source::Camera));

    scene.ready(&[track("cam-new", Source::Camera)]);

    let watch = MediaRequest::Watch {
        track: "cam-new".to_owned(),
        size: 640,
    };
    assert_eq!(scene.media.state(), MediaState::Connected);
    assert_eq!(scene.sent(), [Source::Camera; 2]);
    assert_eq!(scene.asked("watch").last(), Some(&&watch));
}

#[test]
fn another_worker_goes_on_at_once_and_with_the_same_mute() {
    let mut scene = Scene::connected(&[microphone()]);
    scene.publish(Source::Microphone, speech());
    scene.mute(true);
    scene.wait(seconds(2));
    scene.ready(&[track("mic-new", Source::Microphone)]);

    let tracks = scene.media.tracks().map(|it| it.track.track.as_str());
    assert_eq!(tracks.collect::<Vec<_>>(), ["mic-new"]);
    assert_eq!(scene.largest(Source::Microphone), None);
    assert_eq!(scene.start_overs, 0);
}

#[test]
fn a_camera_that_was_turned_off_while_no_worker_ran_stays_off() {
    let mut scene = Scene::connected(&[]);
    scene.publish(Source::Camera, picture());
    scene.told(MediaEvent::Unavailable);
    scene.media.unpublish(Source::Camera, scene.now);
    scene.ready(&[]);

    assert_eq!(scene.sent(), [Source::Camera]);
}

#[test]
fn both_connections_look_for_a_new_way_when_the_network_changed() {
    let mut scene = Scene::connected(&[microphone()]);
    scene.publish(Source::Microphone, speech());
    scene.receiving("mic");
    scene.media.network_changed(scene.now);
    scene.settle();

    assert_eq!(scene.asked("restart").len(), 2);
}

#[test]
fn an_answer_that_went_missing_leads_to_a_new_start() {
    let mut scene = Scene::connected(&[]);
    scene.ignored.insert("publish");
    scene.publish(Source::Camera, picture());
    scene.wait(Duration::from_millis(10_001));
    assert_eq!(scene.start_overs, 1);

    scene.ignored.clear();
    scene.ready(&[]);

    assert!(scene.media.sends(Source::Camera));
    assert_eq!(scene.sent(), [Source::Camera; 2]);
    assert_eq!(scene.ended(), []);
}

#[test]
fn an_engine_that_failed_is_started_again_with_everything_that_was_sent() {
    let mut scene = Scene::connected(&[camera()]);
    scene.watch(Some(640));
    scene.publish(Source::Microphone, speech());
    scene.media.engine_ended();
    scene.settle();
    assert_eq!(scene.media.state(), MediaState::Reconnecting);

    scene.media.restart(scene.now);
    scene.wait(Duration::ZERO);
    assert_eq!(scene.start_overs, 1);
    scene.ready(&[camera()]);

    assert_eq!(scene.media.state(), MediaState::Connected);
    assert_eq!(scene.sent(), [Source::Microphone; 2]);
    assert_eq!(scene.asked("watch").len(), 2);
}

#[test]
fn news_of_an_earlier_link_change_nothing() {
    let mut scene = Scene::connected(&[]);
    let before = scene.link;
    scene.ready(&[]);
    let lost = LinkNews::State {
        direction: Direction::Send,
        state: ConnectionState::Failed,
    };
    scene.media.heard(before, lost, scene.now);

    assert_eq!(scene.media.state(), MediaState::Connected);
}

#[rstest]
#[case::while_it_runs(true)]
#[case::before_it_began(false)]
fn nothing_happens_after_the_end(#[case] is_connected: bool) {
    let mut scene = Scene::new();
    if is_connected {
        scene.ready(&[]);
        scene.publish(Source::Camera, picture());
    }
    scene.media.close();
    scene.settle();
    let orders = scene.orders.len();

    scene.publish(Source::Microphone, speech());
    scene.ready(&[]);
    scene.wait(seconds(60));

    assert_eq!(scene.media.state(), MediaState::Closed);
    assert_eq!(scene.orders.len(), orders);
    assert!(!scene.media.sends(Source::Camera));
}

#[test]
fn who_watches_is_passed_on() {
    let mut scene = Scene::connected(&[]);
    scene.told(MediaEvent::Watched {
        source: Source::Screen,
        by: vec![ALICE],
    });

    let watched = MediaAction::Watched {
        source: Source::Screen,
        by: vec![ALICE],
    };
    assert_eq!(scene.other.last(), Some(&watched));
}
