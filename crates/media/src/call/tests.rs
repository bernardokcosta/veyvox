//! A call with clients that say what a browser says, but send no packets.

use std::{net::Ipv4Addr, time::Duration};

use tokio::time::timeout;
use veyvox_domain::ids::ConversationId;

use super::*;
use crate::{config::Config, engine::Engine};

const ALICE: Peer = 1;
const BOB: Peer = 2;
const CAROL: Peer = 3;

struct Lab {
    orders: mpsc::Sender<ToMedia>,
    events: mpsc::Receiver<FromMedia>,
    /// What came while something else was waited for.
    kept: Vec<(Peer, MediaEvent)>,
    capabilities: Value,
    next_id: u32,
    _engine: Engine,
}

impl Lab {
    async fn new() -> Self {
        let config = Config {
            address: Ipv4Addr::LOCALHOST.into(),
            port: 0,
            workers: 1,
            public_hosts: vec!["192.0.2.1".to_owned(), "192.0.2.2".to_owned()],
        };
        let engine = Engine::start(&WorkerManager::new(), &config).await.unwrap();
        let (sender, events) = mpsc::channel(256);
        let call = Call::new(
            engine.open_router().await.unwrap(),
            engine.server.clone(),
            Addresses::new(&config.public_hosts),
            sender,
        );
        let (orders, waiting) = mpsc::channel(256);
        tokio::spawn(call.run(waiting));

        Self {
            orders,
            events,
            kept: Vec::new(),
            capabilities: Value::Null,
            next_id: 0,
            _engine: engine,
        }
    }

    async fn tell(&self, order: ToMedia) {
        self.orders.send(order).await.unwrap();
    }

    /// Somebody enters, and hears the others if they `listen`.
    async fn enter(&mut self, peer: Peer, allowed: Allowed) -> Vec<Track> {
        self.tell(ToMedia::Enter {
            peer,
            room: ConversationId::new(1),
            user_id: UserId::new(peer),
            allowed,
        })
        .await;
        let ready = self
            .wait_for(peer, |event| matches!(event, MediaEvent::Ready { .. }))
            .await;
        let MediaEvent::Ready {
            rtp_capabilities,
            tracks,
            ..
        } = ready
        else {
            unreachable!()
        };
        self.capabilities = rtp_capabilities;
        tracks
    }

    async fn listen(&mut self, peer: Peer) {
        self.listen_with(peer, self.capabilities.clone()).await;
    }

    async fn listen_with(&mut self, peer: Peer, rtp_capabilities: Value) {
        self.ask(peer, MediaRequest::Listen { rtp_capabilities })
            .await
            .unwrap();
    }

    async fn ask(&mut self, peer: Peer, request: MediaRequest) -> Result<Option<Value>, String> {
        self.next_id += 1;
        let asked = self.next_id;
        self.tell(ToMedia::Ask {
            peer,
            id: asked,
            request,
        })
        .await;
        let answer = self
            .wait_for(
                peer,
                |event| matches!(event, MediaEvent::Answer { id, .. } if *id == asked),
            )
            .await;
        match answer {
            MediaEvent::Answer {
                error: Some(error), ..
            } => Err(error),
            MediaEvent::Answer { data, .. } => Ok(data),
            _ => unreachable!(),
        }
    }

    async fn publish(&mut self, peer: Peer, source: Source) -> Result<String, String> {
        let rtp_parameters = if source.is_audio() {
            sound(peer)
        } else {
            picture(peer)
        };
        self.publish_as(peer, source, rtp_parameters).await
    }

    async fn publish_as(
        &mut self,
        peer: Peer,
        source: Source,
        rtp_parameters: Value,
    ) -> Result<String, String> {
        self.listen(peer).await;
        let request = MediaRequest::Publish {
            source,
            rtp_parameters,
            sizes: if source.is_audio() {
                Vec::new()
            } else {
                vec![320, 640, 1280]
            },
        };
        let answer = self.ask(peer, request).await?.unwrap();
        Ok(answer["track"].as_str().unwrap().to_owned())
    }

    async fn wait_for(&mut self, peer: Peer, is_it: impl Fn(&MediaEvent) -> bool) -> MediaEvent {
        if let Some(index) = self
            .kept
            .iter()
            .position(|(to, event)| *to == peer && is_it(event))
        {
            return self.kept.remove(index).1;
        }
        loop {
            let next = timeout(Duration::from_secs(5), self.events.recv()).await;
            let Some(FromMedia::Tell { peer: to, event }) = next.expect("it was told in time")
            else {
                panic!("the call ended")
            };
            if to == peer && is_it(&event) {
                return event;
            }
            self.kept.push((to, event));
        }
    }

    /// Everything somebody was told by now, and forgets it.
    async fn told(&mut self, peer: Peer) -> Vec<MediaEvent> {
        // An answer comes after everything before it.
        drop(
            self.ask(
                peer,
                MediaRequest::Unpublish {
                    source: Source::ScreenAudio,
                },
            )
            .await,
        );
        let (theirs, others) = std::mem::take(&mut self.kept)
            .into_iter()
            .partition(|(to, _)| *to == peer);
        self.kept = others;
        theirs.into_iter().map(|(_, event)| event).collect()
    }

    async fn receiving(&mut self, peer: Peer, wanted: &str) {
        self.wait_for(
            peer,
            |event| matches!(event, MediaEvent::Receiving { track, .. } if track == wanted),
        )
        .await;
    }
}

fn sound(peer: Peer) -> Value {
    json!({
        "mid": "0",
        "codecs": [{
            "mimeType": "audio/opus", "payloadType": 111, "clockRate": 48000, "channels": 2,
            "parameters": { "minptime": 10, "useinbandfec": 1 },
            "rtcpFeedback": [{ "type": "transport-cc", "parameter": "" }],
        }],
        "headerExtensions": [],
        "encodings": [{ "ssrc": 1000 + peer, "dtx": false }],
        "rtcp": { "cname": format!("peer{peer}"), "reducedSize": true },
    })
}

fn picture(peer: Peer) -> Value {
    json!({
        "mid": "1",
        "codecs": [{
            "mimeType": "video/VP8", "payloadType": 96, "clockRate": 90000, "parameters": {},
            "rtcpFeedback": [{ "type": "nack", "parameter": "pli" }],
        }],
        "headerExtensions": [],
        "encodings": [
            { "ssrc": 2000 + peer * 10, "maxBitrate": 150_000 },
            { "ssrc": 2001 + peer * 10, "maxBitrate": 500_000 },
            { "ssrc": 2002 + peer * 10, "maxBitrate": 1_500_000 },
        ],
        "rtcp": { "cname": format!("peer{peer}") },
    })
}

/// The same with H.265.
fn newer_picture(peer: Peer) -> Value {
    let mut picture = picture(peer);
    let codec = &mut picture["codecs"][0];
    codec["mimeType"] = json!("video/H265");
    codec["parameters"] =
        json!({ "profile-id": 1, "tier-flag": 0, "level-id": 153, "tx-mode": "SRST" });
    picture
}

fn muted() -> Allowed {
    Allowed {
        speak: false,
        ..Allowed::ALL
    }
}

#[tokio::test]
async fn a_client_is_told_every_address_and_the_best_one_first() {
    let mut lab = Lab::new().await;
    lab.tell(ToMedia::Enter {
        peer: ALICE,
        room: ConversationId::new(1),
        user_id: UserId::new(1),
        allowed: Allowed::ALL,
    })
    .await;

    let ready = lab.wait_for(ALICE, |_| true).await;

    let MediaEvent::Ready { send, .. } = ready else {
        panic!("{ready:?}")
    };
    let candidates: Vec<(String, String, u64)> = send["iceCandidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|candidate| {
            (
                candidate["address"].as_str().unwrap().to_owned(),
                candidate["protocol"].as_str().unwrap().to_owned(),
                candidate["priority"].as_u64().unwrap(),
            )
        })
        .collect();
    let best = candidates.iter().max_by_key(|(_, _, rank)| rank).unwrap();
    assert_eq!(candidates.len(), 4);
    assert_eq!((best.0.as_str(), best.1.as_str()), ("192.0.2.1", "udp"));
}

#[tokio::test]
async fn whoever_listens_hears_everybody_without_asking() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    let before = lab.publish(ALICE, Source::Microphone).await.unwrap();

    let tracks = lab.enter(BOB, Allowed::ALL).await;
    lab.listen(BOB).await;
    lab.receiving(BOB, &before).await;
    lab.enter(CAROL, Allowed::ALL).await;
    let after = lab.publish(CAROL, Source::Microphone).await.unwrap();
    lab.receiving(BOB, &after).await;

    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].user_id, UserId::new(ALICE));
}

/// What a client asked of a worker that ended can come before it is ready for another one.
#[tokio::test]
async fn whoever_listens_again_gets_every_microphone_again() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    let microphone = lab.publish(ALICE, Source::Microphone).await.unwrap();
    lab.enter(BOB, Allowed::ALL).await;

    for _ in 0..2 {
        lab.listen(BOB).await;
        lab.receiving(BOB, &microphone).await;
    }
}

#[tokio::test]
async fn a_camera_is_only_sent_to_whoever_watches_it() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.enter(BOB, Allowed::ALL).await;
    lab.listen(BOB).await;

    let camera = lab.publish(ALICE, Source::Camera).await.unwrap();
    let told = lab.told(BOB).await;
    lab.ask(
        BOB,
        MediaRequest::Watch {
            track: camera.clone(),
            size: 300,
        },
    )
    .await
    .unwrap();

    assert!(
        matches!(&told[..], [MediaEvent::TrackAdded { track }] if track.track == camera),
        "{told:?}"
    );
    lab.receiving(BOB, &camera).await;
    lab.ask(BOB, MediaRequest::Drawing { track: camera })
        .await
        .unwrap();
}

#[tokio::test]
async fn whoever_sends_what_somebody_cannot_play_is_told() {
    let mut lab = Lab::new().await;
    for peer in [ALICE, BOB, CAROL] {
        lab.enter(peer, Allowed::ALL).await;
    }
    lab.listen(BOB).await;
    let mut older = lab.capabilities.clone();
    let codecs = older["codecs"].as_array_mut().unwrap();
    codecs.retain(|codec| codec["mimeType"] != "video/H265");
    lab.listen_with(CAROL, older).await;
    let track = lab
        .publish_as(ALICE, Source::Screen, newer_picture(ALICE))
        .await
        .unwrap();
    let watch = || MediaRequest::Watch {
        track: track.clone(),
        size: 1280,
    };

    lab.ask(BOB, watch()).await.unwrap();
    lab.receiving(BOB, &track).await;
    let before = lab.told(ALICE).await;
    let refused = lab.ask(CAROL, watch()).await;
    let after = lab.told(ALICE).await;

    let is_told = |event: &MediaEvent| matches!(event, MediaEvent::Unplayable { .. });
    assert!(refused.is_err());
    assert!(!before.iter().any(is_told), "{before:?}");
    assert!(after.iter().any(is_told), "{after:?}");
}

#[tokio::test]
async fn a_sender_is_told_the_largest_size_somebody_wants() {
    let mut lab = Lab::new().await;
    for peer in [ALICE, BOB, CAROL] {
        lab.enter(peer, Allowed::ALL).await;
        lab.listen(peer).await;
    }
    let track = lab.publish(ALICE, Source::Screen).await.unwrap();

    for (peer, size) in [(BOB, 1920), (CAROL, 200), (BOB, 500)] {
        let track = track.clone();
        lab.ask(peer, MediaRequest::Watch { track, size })
            .await
            .unwrap();
    }
    lab.ask(
        BOB,
        MediaRequest::Unwatch {
            track: track.clone(),
        },
    )
    .await
    .unwrap();
    lab.tell(ToMedia::Leave { peer: CAROL }).await;

    let sizes: Vec<_> = lab
        .told(ALICE)
        .await
        .into_iter()
        .filter_map(|event| match event {
            MediaEvent::Wanted { source, size } => {
                assert_eq!(source, Source::Screen);
                Some(size)
            }
            _ => None,
        })
        .collect();
    assert_eq!(sizes, [None, Some(2), Some(1), Some(0), None]);
}

#[tokio::test]
async fn a_sender_is_told_who_watches_and_the_others_are_not() {
    let mut lab = Lab::new().await;
    for peer in [ALICE, BOB, CAROL] {
        lab.enter(peer, Allowed::ALL).await;
        lab.listen(peer).await;
    }
    let track = lab.publish(ALICE, Source::Screen).await.unwrap();

    // The second size of Bob does not make him a second one who watches.
    for (peer, size) in [(CAROL, 200), (BOB, 200), (BOB, 1920)] {
        let track = track.clone();
        lab.ask(peer, MediaRequest::Watch { track, size })
            .await
            .unwrap();
    }
    lab.ask(BOB, MediaRequest::Unwatch { track }).await.unwrap();
    lab.tell(ToMedia::Leave { peer: CAROL }).await;

    let watched = |events: Vec<MediaEvent>| -> Vec<usize> {
        events
            .into_iter()
            .filter_map(|event| match event {
                MediaEvent::Watched { source, by } => {
                    assert_eq!(source, Source::Screen);
                    Some(by.len())
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(watched(lab.told(ALICE).await), [1, 2, 1, 0]);
    assert_eq!(watched(lab.told(BOB).await), [0; 0]);
}

#[tokio::test]
async fn a_picture_that_is_not_allowed_is_refused_and_one_that_was_ends() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.enter(BOB, Allowed::ALL).await;
    let camera = lab.publish(ALICE, Source::Camera).await.unwrap();

    let allowed = Allowed {
        camera: false,
        ..Allowed::ALL
    };
    lab.tell(ToMedia::Allow {
        peer: ALICE,
        allowed,
    })
    .await;

    let is_end = |event: &MediaEvent| matches!(event, MediaEvent::TrackRemoved { track } if *track == camera);
    lab.wait_for(ALICE, is_end).await;
    lab.wait_for(BOB, is_end).await;
    assert!(lab.publish(ALICE, Source::Camera).await.is_err());
    assert!(lab.publish(ALICE, Source::Screen).await.is_ok());
}

/// The client may still say it goes on: what counts is what is allowed.
#[tokio::test]
async fn a_microphone_that_was_silenced_stays_and_cannot_turn_itself_on() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, muted()).await;
    lab.enter(BOB, Allowed::ALL).await;
    lab.listen(BOB).await;

    let track = lab.publish(ALICE, Source::Microphone).await.unwrap();
    lab.receiving(BOB, &track).await;
    let resume = MediaRequest::Pause {
        source: Source::Microphone,
        paused: false,
    };
    lab.ask(ALICE, resume).await.unwrap();

    let told = lab.told(BOB).await;
    assert!(
        !told
            .iter()
            .any(|event| matches!(event, MediaEvent::TrackRemoved { .. })),
        "{told:?}"
    );
}

#[tokio::test]
async fn somebody_may_send_a_camera_before_their_microphone() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.listen(ALICE).await;
    let mut camera = picture(ALICE);
    camera["rtcp"] = json!({ "cname": "", "reducedSize": true });

    let sent = lab
        .ask(
            ALICE,
            MediaRequest::Publish {
                source: Source::Camera,
                rtp_parameters: camera,
                sizes: Vec::new(),
            },
        )
        .await;

    assert!(sent.is_ok(), "{sent:?}");
    assert!(lab.publish(ALICE, Source::Microphone).await.is_ok());
}

#[tokio::test]
async fn everybody_is_told_when_somebody_leaves_and_when_a_track_is_replaced() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.enter(BOB, Allowed::ALL).await;
    let first = lab.publish(ALICE, Source::Microphone).await.unwrap();
    let second = lab.publish(ALICE, Source::Microphone).await.unwrap();
    lab.tell(ToMedia::Leave { peer: ALICE }).await;

    let removed: Vec<_> = lab
        .told(BOB)
        .await
        .into_iter()
        .filter_map(|event| match event {
            MediaEvent::TrackRemoved { track } => Some(track),
            _ => None,
        })
        .collect();

    assert_eq!(removed, [first, second]);
}

#[tokio::test]
async fn a_request_that_makes_no_sense_is_answered_and_breaks_nothing() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;

    for request in [
        MediaRequest::Listen {
            rtp_capabilities: json!("everything"),
        },
        MediaRequest::Connect {
            direction: Direction::Send,
            dtls_parameters: json!({}),
        },
        MediaRequest::Publish {
            source: Source::Camera,
            rtp_parameters: sound(ALICE),
            sizes: Vec::new(),
        },
        MediaRequest::Watch {
            track: "nothing".to_owned(),
            size: 100,
        },
        MediaRequest::Pause {
            source: Source::Screen,
            paused: true,
        },
    ] {
        assert!(
            lab.ask(ALICE, request.clone()).await.is_err(),
            "{request:?}"
        );
    }

    assert!(lab.publish(ALICE, Source::Camera).await.is_ok());
}

#[tokio::test]
async fn a_client_can_ask_for_a_way_around_a_connection_that_broke() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.listen(ALICE).await;

    let direction = Direction::Receive;
    let answer = lab.ask(ALICE, MediaRequest::Restart { direction }).await;

    assert!(answer.unwrap().unwrap()["usernameFragment"].is_string());
}

#[tokio::test]
async fn the_sound_of_a_bot_becomes_a_microphone() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    lab.enter(BOB, Allowed::ALL).await;
    lab.listen(BOB).await;

    for _ in 0..3 {
        lab.tell(ToMedia::Sound {
            peer: ALICE,
            opus: BASE64_STANDARD.encode([0xfc, 0xff, 0xfe]),
        })
        .await;
    }

    let added = lab
        .wait_for(BOB, |event| matches!(event, MediaEvent::TrackAdded { .. }))
        .await;
    let MediaEvent::TrackAdded { track } = added else {
        unreachable!()
    };
    lab.receiving(BOB, &track.track).await;
    assert_eq!(track.source, Source::Microphone);
    assert_eq!(track.user_id, UserId::new(ALICE));
}

#[test]
fn the_smallest_picture_that_fills_what_is_drawn_is_sent() {
    let sizes = [320, 640, 1280];

    assert_eq!(layer_for(&sizes, 200), 0);
    assert_eq!(layer_for(&sizes, 320), 0);
    assert_eq!(layer_for(&sizes, 321), 1);
    assert_eq!(layer_for(&sizes, 4000), 2);
    assert_eq!(layer_for(&[], 4000), 0);
}

/// After its worker ended, a call goes on with another one. What a client asked before
/// it knew must not touch the new connections.
#[tokio::test]
async fn nothing_is_done_for_somebody_before_they_say_what_they_play() {
    let mut lab = Lab::new().await;
    lab.enter(ALICE, Allowed::ALL).await;
    let publish = || MediaRequest::Publish {
        source: Source::Microphone,
        rtp_parameters: sound(ALICE),
        sizes: Vec::new(),
    };

    let before = lab.ask(ALICE, publish()).await;
    lab.listen(ALICE).await;
    let after = lab.ask(ALICE, publish()).await;

    assert!(before.is_err());
    assert!(after.is_ok());
}
