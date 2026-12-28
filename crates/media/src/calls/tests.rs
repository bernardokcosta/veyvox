//! Workers that only exist here: a test starts them, lets them say things and ends them.

use serde_json::Value;
use veyvox_protocol::media::MediaRequest;

use super::*;

const HERE: ConversationId = ConversationId::new(1);
const THERE: ConversationId = ConversationId::new(2);
const ALICE: Peer = 1;
const BOB: Peer = 2;
const CAROL: Peer = 3;
const DAVE: Peer = 4;

struct Lab {
    calls: Calls,
    now: Instant,
    /// What each worker was told and nobody looked at yet, by position.
    told: Vec<Option<mpsc::Receiver<ToMedia>>>,
}

impl Lab {
    /// Everybody knows from the start that no worker runs yet, which is not told here.
    fn new(workers: u16) -> Self {
        let mut lab = Self {
            calls: Calls::new(workers),
            now: Instant::now(),
            told: (0..workers).map(|_| None).collect(),
        };
        for index in 0..usize::from(workers) {
            lab.start(index);
        }
        lab.calls.take_events();
        lab
    }

    fn start(&mut self, index: usize) {
        self.start_with_room_for(index, 64);
    }

    fn start_with_room_for(&mut self, index: usize, orders: usize) {
        self.begin(index, orders);
        self.say(index, FromMedia::Started);
    }

    /// It runs, but does not have its port yet.
    fn begin(&mut self, index: usize, orders: usize) {
        let (sender, told) = mpsc::channel(orders);
        self.told[index] = Some(told);
        self.calls.hear(index, News::Started(sender), self.now);
    }

    fn say(&mut self, index: usize, event: FromMedia) {
        self.calls.hear(index, News::Said(event), self.now);
    }

    fn end(&mut self, index: usize) {
        self.calls.hear(index, News::Ended, self.now);
    }

    fn enter(&mut self, peer: Peer, room: ConversationId) {
        let order = enter(peer, room, Allowed::ALL);
        self.calls.obey(order, self.now);
    }

    fn leave(&mut self, peer: Peer) {
        self.calls.obey(ToMedia::Leave { peer }, self.now);
    }

    /// The worker at a position lets somebody connect.
    fn ready(&mut self, index: usize, peer: Peer) {
        self.say(
            index,
            FromMedia::Tell {
                peer,
                event: ready(),
            },
        );
    }

    /// What the worker at a position was told since the last time.
    fn told(&mut self, index: usize) -> Vec<ToMedia> {
        let told = self.told[index].as_mut().unwrap();
        std::iter::from_fn(|| told.try_recv().ok()).collect()
    }

    /// Who was told that they have no sound.
    fn unavailable(&mut self) -> Vec<Peer> {
        let mut peers: Vec<_> = self
            .calls
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                FromMedia::Tell {
                    peer,
                    event: MediaEvent::Unavailable,
                } => Some(peer),
                _ => None,
            })
            .collect();
        peers.sort_unstable();
        peers
    }
}

const fn enter(peer: Peer, room: ConversationId, allowed: Allowed) -> ToMedia {
    ToMedia::Enter {
        peer,
        room,
        user_id: UserId::new(peer),
        allowed,
    }
}

const fn ready() -> MediaEvent {
    MediaEvent::Ready {
        rtp_capabilities: Value::Null,
        send: Value::Null,
        receive: Value::Null,
        tracks: Vec::new(),
    }
}

#[tokio::test]
async fn a_new_call_goes_to_the_worker_with_the_fewest_people_and_stays_together() {
    let mut lab = Lab::new(2);

    lab.enter(ALICE, HERE);
    lab.enter(CAROL, THERE);
    lab.enter(BOB, HERE);

    assert_eq!(lab.told(0).len(), 2);
    assert_eq!(lab.told(1), [enter(CAROL, THERE, Allowed::ALL)]);
}

#[tokio::test]
async fn only_the_calls_of_the_worker_that_ended_move() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.enter(BOB, HERE);
    lab.enter(CAROL, THERE);
    lab.told(1);
    let silenced = Allowed {
        speak: false,
        ..Allowed::ALL
    };
    lab.calls.obey(
        ToMedia::Allow {
            peer: BOB,
            allowed: silenced,
        },
        lab.now,
    );

    lab.end(0);

    // Carol's place is not mentioned, and Bob stays silenced.
    assert_eq!(
        lab.told(1),
        [enter(ALICE, HERE, Allowed::ALL), enter(BOB, HERE, silenced)]
    );
    assert_eq!(lab.unavailable(), [0; 0]);
}

#[tokio::test]
async fn a_call_without_any_worker_waits_for_the_first_one_that_is_back() {
    let mut lab = Lab::new(1);
    lab.enter(ALICE, HERE);

    lab.end(0);
    let interrupted = lab.unavailable();
    lab.enter(BOB, HERE);
    let entered = lab.unavailable();
    lab.begin(0, 64);
    let before = lab.told(0);
    lab.say(0, FromMedia::Started);

    assert_eq!((interrupted, entered), (vec![ALICE], vec![BOB]));
    assert_eq!(before, []);
    assert_eq!(
        lab.told(0),
        [
            enter(ALICE, HERE, Allowed::ALL),
            enter(BOB, HERE, Allowed::ALL)
        ]
    );
}

#[tokio::test]
async fn a_worker_that_does_not_get_its_port_changes_nothing_for_the_others() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.enter(CAROL, THERE);
    lab.end(0);
    lab.told(1);
    lab.calls.take_events();

    for _ in 0..3 {
        lab.begin(0, 64);
        lab.end(0);
    }

    assert_eq!(lab.told(1), []);
    assert_eq!(lab.unavailable(), [0; 0]);
    assert_eq!(lab.calls.counted.failures, 1);
    assert_eq!(lab.calls.counted.starts, 5);
}

#[tokio::test]
async fn a_call_that_moved_does_not_move_back() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.end(0);
    lab.told(1);

    lab.start(0);

    assert_eq!(lab.told(0), []);
    assert_eq!(lab.told(1), []);
    lab.enter(CAROL, THERE);
    assert_eq!(lab.told(0), [enter(CAROL, THERE, Allowed::ALL)]);
}

#[tokio::test]
async fn a_second_notice_of_the_same_end_does_nothing() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.end(0);
    lab.told(1);

    lab.end(0);

    assert_eq!(lab.told(1), []);
    assert_eq!(lab.calls.counted.failures, 1);
    assert_eq!(lab.calls.counted.interrupted_calls, 1);
}

#[tokio::test]
async fn what_a_worker_says_of_a_call_it_lost_reaches_nobody() {
    let mut lab = Lab::new(2);
    // The only order it takes is the first one, so the second shows that it is stuck.
    lab.end(0);
    lab.start_with_room_for(0, 1);
    lab.enter(ALICE, HERE);
    lab.enter(BOB, HERE);
    assert_eq!(lab.told(1).len(), 2);
    lab.calls.take_events();

    lab.ready(0, ALICE);
    let late = lab.calls.take_events();
    lab.ready(1, ALICE);

    assert_eq!(late, []);
    assert!(lab.calls.take_events().contains(&FromMedia::Tell {
        peer: ALICE,
        event: ready()
    }));
}

#[tokio::test]
async fn whoever_leaves_or_moves_while_no_worker_runs_is_not_brought_back() {
    let mut lab = Lab::new(1);
    lab.enter(ALICE, HERE);
    lab.enter(BOB, HERE);
    lab.enter(CAROL, HERE);
    lab.end(0);

    lab.leave(ALICE);
    // Whoever goes to another call gets a new place.
    lab.leave(BOB);
    lab.enter(DAVE, THERE);
    lab.start(0);

    let mut told = lab.told(0);
    told.sort_by_key(ToMedia::peer);
    assert_eq!(
        told,
        [
            enter(CAROL, HERE, Allowed::ALL),
            enter(DAVE, THERE, Allowed::ALL)
        ]
    );
}

#[tokio::test]
async fn what_a_client_asks_while_no_worker_runs_is_not_kept_for_the_next_one() {
    let mut lab = Lab::new(1);
    lab.enter(ALICE, HERE);
    lab.end(0);

    let request = MediaRequest::Listen {
        rtp_capabilities: Value::Null,
    };
    lab.calls.obey(
        ToMedia::Ask {
            peer: ALICE,
            id: 1,
            request,
        },
        lab.now,
    );
    lab.start(0);

    assert_eq!(lab.told(0), [enter(ALICE, HERE, Allowed::ALL)]);
}

#[tokio::test]
async fn nothing_is_left_of_calls_once_everybody_left() {
    let mut lab = Lab::new(2);
    for _ in 0..10 {
        lab.enter(ALICE, HERE);
        lab.enter(CAROL, THERE);
        lab.end(0);
        lab.start(0);
        lab.end(1);
        lab.start(1);
        lab.leave(ALICE);
        lab.leave(CAROL);
    }

    assert!(lab.calls.rooms.is_empty());
    assert!(lab.calls.places.is_empty());
}

/// What a client sends may be what ends a worker. It must not end all of them.
#[tokio::test]
async fn a_call_that_loses_two_workers_in_a_row_stays_away_from_the_others() {
    let mut lab = Lab::new(3);
    lab.enter(ALICE, HERE);
    lab.end(0);
    assert_eq!(lab.told(1).len(), 1);

    lab.end(1);
    let waiting = lab.unavailable();
    lab.start(0);
    let elsewhere = (lab.told(0), lab.told(2));
    lab.start(1);

    assert_eq!(waiting, [ALICE]);
    assert_eq!(elsewhere, (vec![], vec![]));
    assert_eq!(lab.told(1), [enter(ALICE, HERE, Allowed::ALL)]);
}

#[tokio::test]
async fn a_call_is_not_suspicious_forever() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.end(0);
    lab.start(0);
    lab.end(1);
    lab.told(0);

    // The port of the other one stays taken.
    lab.now += SUSPICIOUS;
    lab.begin(1, 64);
    lab.end(1);

    assert_eq!(lab.told(0), [enter(ALICE, HERE, Allowed::ALL)]);
}

#[tokio::test]
async fn a_call_waits_no_longer_than_a_minute_for_the_worker_it_was_with() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    assert_eq!(lab.calls.wakes_at(), None);
    lab.end(0);
    lab.start(0);
    lab.end(1);
    lab.told(0);

    // Nothing is heard of any worker meanwhile.
    let wakes_at = lab.calls.wakes_at().unwrap();
    lab.calls.wake(wakes_at - Duration::from_millis(1));
    let too_early = lab.told(0);
    lab.calls.wake(wakes_at);

    assert_eq!(wakes_at, lab.now + SUSPICIOUS);
    assert_eq!(too_early, []);
    assert_eq!(lab.told(0), [enter(ALICE, HERE, Allowed::ALL)]);
    assert_eq!(lab.calls.wakes_at(), None);
}

#[tokio::test]
async fn a_minute_that_is_over_is_not_over_again_and_again() {
    let mut lab = Lab::new(1);
    lab.enter(ALICE, HERE);
    lab.end(0);
    lab.start(0);
    lab.end(0);

    let wakes_at = lab.calls.wakes_at().unwrap();
    lab.calls.wake(wakes_at);

    assert_eq!(lab.calls.wakes_at(), None);
}

#[tokio::test]
async fn whoever_joins_a_call_that_waits_does_not_go_on_without_the_others() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);
    lab.end(0);
    lab.start(0);
    lab.end(1);
    lab.told(0);

    lab.now += SUSPICIOUS;
    lab.enter(BOB, HERE);

    assert_eq!(
        lab.told(0),
        [
            enter(ALICE, HERE, Allowed::ALL),
            enter(BOB, HERE, Allowed::ALL)
        ]
    );
}

#[tokio::test]
async fn an_interruption_counts_from_the_end_of_the_worker_until_somebody_can_connect() {
    let mut lab = Lab::new(1);
    lab.enter(ALICE, HERE);
    lab.enter(BOB, HERE);
    lab.ready(0, ALICE);
    lab.end(0);
    lab.now += Duration::from_millis(1500);
    lab.start(0);
    lab.now += Duration::from_millis(20);
    lab.calls.take_events();

    lab.ready(0, ALICE);
    lab.ready(0, BOB);

    let recovered: Vec<_> = lab
        .calls
        .take_events()
        .into_iter()
        .filter(|event| matches!(event, FromMedia::Recovered { .. }))
        .collect();
    assert_eq!(recovered, [FromMedia::Recovered { milliseconds: 1520 }]);
}

#[tokio::test]
async fn the_server_hears_how_many_workers_there_are() {
    let mut lab = Lab::new(2);
    lab.enter(ALICE, HERE);

    lab.end(0);

    assert!(
        lab.calls
            .take_events()
            .contains(&FromMedia::Workers(Workers {
                total: 2,
                available: 1,
                starts: 2,
                failures: 1,
                interrupted_calls: 1,
            }))
    );
}
