use rstest::rstest;
use serde_json::json;

use super::{super::Person, *};

const fn at(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn admission() -> Admission {
    Admission {
        url: "https://example.com:7777/t".to_owned(),
        certificate: String::new(),
        relay: "/api/play".to_owned(),
        ticket: "t".to_owned(),
        stun: None,
    }
}

fn roster(seats: &[(u8, &str)], ticks_per_second: Option<u32>) -> Vec<u8> {
    let players: Vec<_> = seats
        .iter()
        .map(|(seat, id)| json!({ "seat": seat, "userId": id, "connected": true }))
        .collect();
    let roster = json!({
        "seat": seats[0].0,
        "players": players,
        "ticksPerSecond": ticks_per_second,
    });
    [&[2], roster.to_string().as_bytes()].concat()
}

/// Everything there is to do.
fn all(session: &mut Session) -> Vec<Do> {
    std::iter::from_fn(|| session.take()).collect()
}

fn states(todo: &[Do]) -> Vec<State> {
    todo.iter()
        .filter_map(|it| match it {
            Do::Tell(Heard::State { state, .. }) => Some(*state),
            _ => None,
        })
        .collect()
}

fn errors(todo: &[Do]) -> Vec<Trouble> {
    todo.iter()
        .filter_map(|it| match it {
            Do::Tell(Heard::Error { code }) => Some(*code),
            _ => None,
        })
        .collect()
}

fn sent(todo: Vec<Do>) -> Vec<(Vec<u8>, Way)> {
    todo.into_iter()
        .filter_map(|it| match it {
            Do::Send(message, way) => Some((message, way)),
            _ => None,
        })
        .collect()
}

/// A session with these people in it. The first one is us.
fn open(seats: &[(u8, &str)], ticks_per_second: Option<u32>) -> Session {
    let mut session = Session::new(People::new(), false, at(0));
    session.admitted(Ok(admission()), at(0));
    session.connected(at(0));
    session.receive(&roster(seats, ticks_per_second), Way::Reliable, at(0));
    assert!(session.is_open());
    all(&mut session);
    session
}

const TWO: [(u8, &str); 2] = [(0, "me"), (1, "bob")];

fn text(to: To, text: &str, way: Way) -> Parcel {
    Parcel {
        to,
        way,
        data: Data::Text(text.to_owned()),
    }
}

fn people(people: &[&str]) -> To {
    To::People(people.iter().map(ToString::to_string).collect())
}

#[test]
fn it_is_open_once_the_server_says_who_is_there() {
    let bob = Person {
        display_name: "Bob".to_owned(),
        avatar_url: None,
    };
    let known = People::from([("bob".to_owned(), bob)]);
    let mut session = Session::new(known, false, at(0));
    let todo = all(&mut session);
    assert_eq!(states(&todo), [State::Reconnecting]);
    assert_eq!(todo.last(), Some(&Do::Admit));

    session.admitted(Ok(admission()), at(1));
    assert_eq!(
        all(&mut session),
        [Do::Connect(admission(), Route::Direct, DIRECT_PATIENCE)]
    );
    session.connected(at(2));
    assert_eq!(all(&mut session), []);

    session.receive(&roster(&TWO, None), Way::Reliable, at(3));
    let todo = all(&mut session);
    assert_eq!(states(&todo), [State::Open]);
    let Some(Do::Tell(Heard::Peers { peers, seat: 0, .. })) = todo.last() else {
        panic!("nobody is told of: {todo:?}");
    };
    assert_eq!(peers.len(), 1);
    assert_eq!((peers[0].display_name.as_str(), peers[0].seat), ("Bob", 1));
}

#[test]
fn it_goes_through_the_server_where_udp_does_not_get_through_and_stays_there() {
    let mut session = Session::new(People::new(), false, at(0));
    session.admitted(Ok(admission()), at(0));
    session.lost(at(2_500));
    all(&mut session);
    session.tick(false, at(2_600));
    assert_eq!(all(&mut session), []);
    session.tick(false, at(2_750));
    assert!(all(&mut session).contains(&Do::Admit));

    session.admitted(Ok(admission()), at(2_750));
    assert_eq!(
        all(&mut session),
        [Do::Connect(admission(), Route::Relay, RELAY_PATIENCE)]
    );
    session.connected(at(2_800));
    session.receive(&roster(&TWO, None), Way::Reliable, at(2_800));
    session.lost(at(9_000));
    session.admitted(Ok(admission()), at(9_000));
    let todo = all(&mut session);
    assert!(matches!(todo.last(), Some(Do::Connect(_, Route::Relay, _))));
}

#[test]
fn it_comes_back_by_itself_with_a_new_ticket() {
    let mut session = open(&TWO, None);
    session.lost(at(1_000));
    let todo = all(&mut session);
    assert_eq!(states(&todo), [State::Reconnecting]);
    assert_eq!(todo.last(), Some(&Do::Admit));

    session.admitted(Ok(admission()), at(1_000));
    session.connected(at(1_001));
    // Who was there before may have left.
    assert!(!session.is_open());
    session.receive(&roster(&TWO, None), Way::Reliable, at(1_002));
    assert!(session.is_open());
}

#[test]
fn it_asks_again_while_the_server_is_not_ready_but_not_without_a_pause() {
    let mut session = Session::new(People::new(), false, at(0));
    let mut asked = Vec::new();
    for now in (0..6_000).step_by(25) {
        session.tick(false, at(now));
        for it in all(&mut session) {
            if it == Do::Admit {
                asked.push(now);
                session.admitted(Err(NoAdmission::Later), at(now));
            }
        }
    }
    assert_eq!(asked, [0, 250, 1_250, 3_250, 5_250]);
}

#[rstest]
#[case(NoAdmission::NotPermitted, Trouble::NotPermitted)]
#[case(NoAdmission::Closed, Trouble::Closed)]
fn it_ends_when_somebody_may_not_be_there(#[case] answer: NoAdmission, #[case] error: Trouble) {
    let mut session = Session::new(People::new(), false, at(0));
    session.admitted(Err(answer), at(0));
    let todo = all(&mut session);
    assert_eq!(errors(&todo), [error]);
    assert_eq!(states(&todo).last(), Some(&State::Closed));
    session.tick(false, at(60_000));
    assert_eq!(all(&mut session), []);
}

#[test]
fn it_ends_for_good_when_the_game_closes_it() {
    let mut session = open(&TWO, None);
    session.close(at(0));
    assert!(all(&mut session).contains(&Do::HangUp));
    session.lost(at(0));
    session.tick(false, at(60_000));
    session.receive(&roster(&TWO, None), Way::Reliable, at(60_000));
    assert_eq!(all(&mut session), []);
}

#[test]
fn messages_go_to_the_people_they_are_for() {
    let mut session = open(&[(0, "me"), (1, "bob"), (5, "carol")], None);
    session.send(&text(people(&["carol"]), "1", Way::Reliable), at(0));
    session.send(&text(people(&["bob", "carol"]), "2", Way::Fast), at(0));
    session.send(&text(To::All, "3", Way::Fast), at(0));
    let sent = sent(all(&mut session));
    let expected = [
        (vec![3, 5, b'1'], Way::Reliable),
        (vec![3, 255, b'2'], Way::Fast),
        (vec![3, 255, b'3'], Way::Fast),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn nobody_who_is_not_there_is_reached() {
    let mut session = open(&TWO, None);
    session.send(&text(people(&["dave", "bob"]), "x", Way::Fast), at(0));
    session.send(&text(people(&["me"]), "x", Way::Fast), at(0));
    session.send(&text(To::Game, "x", Way::Fast), at(0));
    let todo = all(&mut session);
    assert_eq!(errors(&todo), [Trouble::NotPeer]);
    assert_eq!(sent(todo), [(vec![3, 1, b'x'], Way::Fast)]);
}

#[test]
fn the_rules_on_the_server_are_reached_if_there_are_some() {
    let mut session = open(&TWO, Some(128));
    session.send(&text(To::Game, "x", Way::Fast), at(0));
    session.receive(&[1, GAME, 9], Way::Fast, at(0));
    let todo = all(&mut session);
    assert!(todo.contains(&Do::Tell(Heard::Message {
        from: "game".to_owned(),
        way: Way::Fast,
        data: Data::Bytes(vec![9]),
    })));
    assert_eq!(sent(todo), [(vec![3, GAME, b'x'], Way::Fast)]);
}

#[test]
fn messages_come_with_whoever_sent_them() {
    let mut session = open(&TWO, None);
    session.receive(&[3, 1, b'a'], Way::Reliable, at(0));
    session.receive(&[3, 9, b'b'], Way::Reliable, at(0));
    session.receive(b"\x04\x01{}", Way::Reliable, at(0));
    let heard = Heard::Message {
        from: "bob".to_owned(),
        way: Way::Reliable,
        data: Data::Text("a".to_owned()),
    };
    assert_eq!(
        all(&mut session),
        [Do::Tell(heard), Do::Signal("bob".to_owned(), json!({}))]
    );
}

#[test]
fn messages_have_limits() {
    let mut session = open(&TWO, None);
    let mut send = |size, way| {
        let parcel = Parcel {
            to: To::All,
            way,
            data: Data::Bytes(vec![0; size]),
        };
        session.send(&parcel, at(0));
    };
    send(MOST_FAST + 1, Way::Fast);
    send(MOST_FAST, Way::Fast);
    send(MAX_RELIABLE + 1, Way::Reliable);
    for _ in 0..450 {
        send(1, Way::Fast);
    }
    let todo = all(&mut session);
    assert_eq!(errors(&todo), [Trouble::TooLarge, Trouble::RateLimited]);
    assert_eq!(sent(todo).len(), 400);
}

#[test]
fn messages_are_refused_while_away_only_if_they_had_to_arrive() {
    let mut session = open(&TWO, None);
    session.lost(at(0));
    all(&mut session);
    session.send(&text(To::All, "x", Way::Fast), at(0));
    assert_eq!(all(&mut session), []);
    session.send(&text(To::All, "x", Way::Reliable), at(0));
    assert_eq!(errors(&all(&mut session)), [Trouble::Closed]);
}

#[test]
fn a_game_hears_how_good_its_connection_is() {
    let mut session = open(&TWO, None);
    session.tick(false, at(250));
    let sent = sent(all(&mut session));
    let [(ping, Way::Fast)] = sent.as_slice() else {
        panic!("no ping: {sent:?}");
    };
    let answer = [ping.as_slice(), &[0; 8]].concat();
    session.receive(&answer, Way::Fast, at(290));
    session.tick(false, at(1_000));
    let quality = all(&mut session).into_iter().find_map(|it| match it {
        Do::Tell(Heard::State {
            rtt_ms,
            loss_percent,
            ..
        }) => Some((rtt_ms, loss_percent)),
        _ => None,
    });
    assert_eq!(quality, Some((Some(40), Some(0))));
}

#[test]
fn a_game_hears_that_messages_wait_once_that_lasts() {
    let mut session = open(&TWO, None);
    let mut is_congested = |is_behind, now| {
        session.tick(is_behind, at(now));
        all(&mut session).into_iter().find_map(|it| match it {
            Do::Tell(Heard::State { is_congested, .. }) => Some(is_congested),
            _ => None,
        })
    };
    assert_eq!(is_congested(true, 25), None);
    assert_eq!(is_congested(true, 50), None);
    assert_eq!(is_congested(true, 75), Some(true));
    assert_eq!(is_congested(false, 100), Some(false));
}

#[test]
fn who_asks_again_gets_everything_again() {
    let mut session = open(&TWO, None);
    session.repeat(at(0));
    let todo = all(&mut session);
    assert_eq!(states(&todo), [State::Open]);
    assert!(matches!(todo.last(), Some(Do::Tell(Heard::Peers { .. }))));
}

#[test]
fn what_a_game_hears_is_written_as_in_a_browser() {
    let written = |heard: &Heard| serde_json::to_value(heard).unwrap();
    let state = Heard::State {
        state: State::Open,
        is_congested: false,
        rtt_ms: Some(40),
        loss_percent: None,
    };
    assert_eq!(
        written(&state),
        json!({ "type": "host:realtime_state", "state": "open", "congested": false, "rttMs": 40 })
    );
    let message = Heard::Message {
        from: "7".to_owned(),
        way: Way::Fast,
        data: Data::Text("a".to_owned()),
    };
    assert_eq!(
        written(&message),
        json!({ "type": "host:realtime_message", "from": "7", "channel": "fast", "data": "a" })
    );
    let error = Heard::Error {
        code: Trouble::RateLimited,
    };
    assert_eq!(
        written(&error),
        json!({ "type": "host:realtime_error", "code": "rate_limited" })
    );
}
