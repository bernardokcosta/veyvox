use rstest::rstest;

use super::{read::is_audio_path, *};
use crate::{
    engine::{Audio, Player, Presentation, Refusal},
    realtime::{People, Person},
};

const NOW: Duration = Duration::ZERO;

/// A game in a room, with a call of Alice and Bob.
pub(crate) fn page() -> GamePage {
    let person = |name: &str| Person {
        display_name: name.to_owned(),
        avatar_url: None,
    };
    GamePage {
        server: "https://chat.example.com".to_owned(),
        game_id: "juno".to_owned(),
        version: "1.0.0".to_owned(),
        room_id: "r1".to_owned(),
        channel_id: "9".parse().unwrap(),
        space_id: "8".parse().unwrap(),
        title: "Juno".to_owned(),
        user: Player {
            id: "1".parse().unwrap(),
            username: "alice".to_owned(),
            display_name: "Alice".to_owned(),
            avatar_url: None,
        },
        locale: "en".to_owned(),
        reduced_motion: false,
        capabilities: serde_json::from_value(json!({ "ranking": true })).unwrap(),
        features: serde_json::from_value(json!({ "realtime": 1 })).unwrap(),
        audio: Audio {
            is_deafened: false,
            sfx_volume: 1.0,
        },
        obstacle: None,
        visibility: Visibility::Shown,
        is_in_call: true,
        people: People::from([
            ("1".to_owned(), person("Alice")),
            ("2".to_owned(), person("Bob")),
        ]),
        stored: BTreeMap::new(),
    }
}

fn game() -> Game {
    Game::new(page(), false)
}

fn all(game: &mut Game) -> Vec<Act> {
    std::iter::from_fn(|| game.take()).collect()
}

fn say(game: &mut Game, message: &Value) -> Vec<Act> {
    game.said(Speaker::Game, &message.to_string(), None, NOW);
    all(game)
}

fn learn(game: &mut Game, fact: Fact) -> Vec<Act> {
    game.learn(fact);
    all(game)
}

fn tell(message: Value) -> Act {
    Act::Page(ToPage::Tell { message })
}

fn sound(sound: Sound) -> Act {
    Act::Page(ToPage::Sound(sound))
}

#[test]
fn a_game_learns_where_it_is_when_it_is_ready() {
    let todo = say(&mut game(), &json!({ "type": "game:ready" }));
    let expected = json!({
        "type": "host:init",
        "protocolVersion": 1,
        "gameId": "juno",
        "version": "1.0.0",
        "roomId": "r1",
        "channelId": "9",
        "spaceId": "8",
        "user": { "id": "1", "username": "alice", "displayName": "Alice", "avatarUrl": null },
        "locale": "en",
        "reducedMotion": false,
        "audio": { "deafened": false, "sfxVolume": 1.0 },
        "focused": true,
        "visible": true,
        "capabilities": { "ranking": true },
        "features": {
            "realtime": 1,
            "realtimeStats": 1,
            "realtimePort": 1,
            "visibility": 1,
            "keyEvents": 1,
            "presentation": 1,
            "registeredSfx": 1,
            "focusReason": 1,
        },
    });
    assert_eq!(todo, [Act::Wish(Wish::Ready), tell(expected)]);
}

#[test]
fn a_question_goes_to_the_server_and_its_answer_comes_back() {
    let mut game = game();
    let todo = say(
        &mut game,
        &json!({
            "type": "game:api_request",
            "requestId": "q",
            "endpoint": "command",
            "method": "POST",
            "query": { "a": "b", "c": 1 },
            "body": { "move": 3 },
        }),
    );
    let question = Question {
        request_id: "q".to_owned(),
        endpoint: Endpoint::Command,
        query: BTreeMap::from([("a".to_owned(), "b".to_owned())]),
        body: Some(json!({ "move": 3 })),
    };
    assert_eq!(todo, [Act::Wish(Wish::Ask(question))]);

    game.answered(Answer {
        request_id: "q".to_owned(),
        result: Err(Refusal {
            status: 409,
            message: "Not now".to_owned(),
            code: Some("conflict".to_owned()),
        }),
    });
    let answer = json!({
        "type": "host:api_response",
        "requestId": "q",
        "ok": false,
        "status": 409,
        "error": "Not now",
        "code": "conflict",
    });
    assert_eq!(all(&mut game), [tell(answer)]);
}

#[rstest]
#[case("command", "GET")]
#[case("state", "POST")]
#[case("users", "GET")]
fn a_question_about_anything_else_is_refused(#[case] endpoint: &str, #[case] method: &str) {
    let request = json!({ "type": "game:api_request", "requestId": "q", "endpoint": endpoint, "method": method });
    let todo = say(&mut game(), &request);
    let [Act::Page(ToPage::Tell { message })] = todo.as_slice() else {
        panic!("{todo:?}");
    };
    assert_eq!(message["status"], 400);
}

#[test]
fn a_game_keeps_things_and_finds_them_again() {
    let mut game = game();
    let set = |value: Value| json!({ "type": "game:storage_set", "requestId": "s", "key": "k", "value": value });
    let answer = |value: Value| {
        tell(
            json!({ "type": "host:storage_response", "requestId": "s", "key": "k", "value": value }),
        )
    };
    assert_eq!(
        say(&mut game, &set("v".into())),
        [
            Act::Wish(Wish::Keep("k".to_owned(), Some("v".to_owned()))),
            answer("v".into()),
        ]
    );
    // The same again needs no writing.
    assert_eq!(say(&mut game, &set("v".into())), [answer("v".into())]);
    assert_eq!(
        say(&mut game, &set("x".repeat(MAX_STORED_VALUE + 1).into())),
        [answer("v".into())]
    );
    let get = json!({ "type": "game:storage_get", "requestId": "s", "key": "k" });
    assert_eq!(say(&mut game, &get), [answer("v".into())]);
    assert_eq!(
        say(&mut game, &set(Value::Null)),
        [
            Act::Wish(Wish::Keep("k".to_owned(), None)),
            answer(Value::Null),
        ]
    );
}

#[test]
fn a_game_keeps_only_so_much() {
    let mut game = game();
    let value = "x".repeat(MAX_STORED_VALUE);
    let kept = (0..100)
        .filter(|index| {
            let set =
                json!({ "type": "game:storage_set", "key": format!("k{index}"), "value": value });
            !say(&mut game, &set).is_empty()
        })
        .count();
    assert_eq!(kept, 31);
    let long = json!({ "type": "game:storage_set", "key": "k".repeat(129), "value": "v" });
    assert_eq!(say(&mut game, &long), []);
}

#[test]
fn sounds_are_as_loud_as_somebody_wants_them() {
    let mut game = game();
    let play = json!({ "type": "game:audio_play_sfx", "assetPath": "a/b.ogg", "volume": 0.5 });
    let file = |volume| {
        sound(Sound::File {
            path: "a/b.ogg".to_owned(),
            volume,
        })
    };
    assert_eq!(say(&mut game, &play), [file(0.5)]);

    let mut audio = Audio {
        is_deafened: false,
        sfx_volume: 1.5,
    };
    learn(&mut game, Fact::Audio(audio));
    assert_eq!(say(&mut game, &play), [file(0.75)]);
    let registered = json!({ "type": "game:audio_play_sfx", "sfxId": "s", "assetPath": "../x" });
    assert_eq!(
        say(&mut game, &registered),
        [sound(Sound::Registered {
            id: "s".to_owned(),
            volume: 1.5,
        })]
    );

    audio.is_deafened = true;
    learn(&mut game, Fact::Audio(audio));
    assert_eq!(say(&mut game, &play), []);
}

#[rstest]
#[case("sounds/a.ogg", true)]
#[case("A.WAV", true)]
#[case("", false)]
#[case("/a.ogg", false)]
#[case("a//b.ogg", false)]
#[case("../a.ogg", false)]
#[case("a/%2E%2e/b.ogg", false)]
#[case("a\\b.ogg", false)]
#[case("c:/a.ogg", false)]
#[case("https://example.org/a.ogg", false)]
#[case("a.ogg?x", false)]
#[case("a.js", false)]
fn a_sound_is_a_file_of_the_game(#[case] path: &str, #[case] is_one: bool) {
    assert_eq!(is_audio_path(path), is_one);
}

#[test]
fn music_plays_only_while_the_game_has_whoever_plays() {
    let mut game = game();
    let play = json!({ "type": "game:audio_music_play", "assetPath": "m.ogg", "volume": 0.4 });
    let music = sound(Sound::Music {
        path: "m.ogg".to_owned(),
        volume: 0.4,
        is_loop: true,
    });
    assert_eq!(say(&mut game, &play), std::slice::from_ref(&music));

    let todo = learn(&mut game, Fact::Obstacle(Some(Obstacle::Covered)));
    let covered = json!({ "type": "host:focus_changed", "focused": false, "reason": "covered" });
    assert_eq!(todo, [tell(covered), sound(Sound::MusicPause)]);
    assert_eq!(say(&mut game, &play), []);

    let todo = learn(&mut game, Fact::Obstacle(None));
    let focused = json!({ "type": "host:focus_changed", "focused": true });
    assert_eq!(todo, [tell(focused), music]);

    say(&mut game, &json!({ "type": "game:audio_music_pause" }));
    learn(&mut game, Fact::Obstacle(Some(Obstacle::Window)));
    assert_eq!(learn(&mut game, Fact::Obstacle(None)).len(), 1);
}

#[test]
fn a_game_hears_what_changes_and_only_that() {
    let mut game = game();
    assert_eq!(learn(&mut game, Fact::Locale("en".to_owned())), []);
    assert_eq!(
        learn(&mut game, Fact::Locale("pt-BR".to_owned())),
        [tell(
            json!({ "type": "host:locale_changed", "locale": "pt-BR" })
        )]
    );
    let minimized =
        json!({ "type": "host:visibility_changed", "visible": false, "reason": "minimized" });
    assert_eq!(
        learn(&mut game, Fact::Visibility(Visibility::Minimized)),
        [tell(minimized)]
    );
    assert_eq!(
        learn(&mut game, Fact::Visibility(Visibility::Navigated)),
        []
    );
    let changed = json!({
        "type": "host:ws_invalidated",
        "channelId": "9",
        "gameId": "juno",
        "roomId": "r1",
    });
    assert_eq!(learn(&mut game, Fact::Changed), [tell(changed)]);
    let presentation = Presentation {
        keep_awake: true,
        ..Presentation::default()
    };
    let shown = json!({
        "type": "host:presentation_changed",
        "immersive": false,
        "orientation": "any",
        "keepAwake": true,
    });
    assert_eq!(
        learn(&mut game, Fact::Presentation(presentation)),
        [tell(shown)]
    );
}

#[test]
fn wishes_reach_the_app() {
    let mut game = game();
    let mut wish = |message: Value| match say(&mut game, &message).pop() {
        Some(Act::Wish(wish)) => Some(wish),
        _ => None,
    };
    assert_eq!(
        wish(json!({ "type": "game:leave_room" })),
        Some(Wish::Leave)
    );
    assert_eq!(
        wish(json!({ "type": "game:minimize" })),
        Some(Wish::Minimize)
    );
    assert_eq!(
        wish(json!({ "type": "game:key_event", "code": "KeyV", "down": true })),
        Some(Wish::Key("KeyV".to_owned(), true))
    );
    assert_eq!(
        wish(json!({ "type": "game:key_event", "code": "x".repeat(33), "down": true })),
        None
    );
    assert_eq!(
        wish(json!({ "type": "game:set_keys", "codes": ["KeyW", 7, ""] })),
        Some(Wish::Keys(vec!["KeyW".to_owned()]))
    );
    let wanted = Presentation {
        is_immersive: true,
        ..Presentation::default()
    };
    assert_eq!(
        wish(json!({ "type": "game:set_presentation", "immersive": true, "orientation": "up" })),
        Some(Wish::Present(wanted))
    );
}

#[rstest]
#[case("[]")]
#[case("{")]
#[case(r#"{"type":"host:init"}"#)]
#[case(r#"{"type":"game:nothing"}"#)]
#[case(r#"{"type":"game:realtime_send","to":7,"channel":"fast","data":"x"}"#)]
fn nonsense_is_left_out(#[case] message: &str) {
    let mut game = game();
    game.said(Speaker::Game, message, None, NOW);
    assert_eq!(all(&mut game), []);
}

fn open(is_with_port: bool) -> Value {
    json!({ "type": "game:realtime_open", "requestId": "o", "port": is_with_port })
}

fn admission() -> Admission {
    Admission {
        url: "https://example.com/t".to_owned(),
        certificate: String::new(),
        relay: "/api/play".to_owned(),
        ticket: "t".to_owned(),
        stun: Some("stun:example.com:3478".to_owned()),
    }
}

/// Connects a game, with Bob in the room.
fn connect(game: &mut Game) {
    say(game, &open(false));
    game.admitted(Ok(admission()), NOW);
    game.connected(NOW);
    let roster = json!({
        "seat": 0,
        "players": [
            { "seat": 0, "userId": "1", "connected": true },
            { "seat": 1, "userId": "2", "connected": true },
        ],
    });
    let roster = [&[2], roster.to_string().as_bytes()].concat();
    game.receive(&roster, Way::Reliable, NOW);
    all(game);
}

#[test]
fn a_connection_is_opened_with_or_without_a_port() {
    for is_with_port in [false, true] {
        let mut game = game();
        let todo = say(&mut game, &open(is_with_port));
        let answer = json!({
            "type": "host:realtime_opened",
            "requestId": "o",
            "ok": true,
            "selfId": "1",
            "maxFastBytes": 1100,
            "maxReliableBytes": 16_384,
        });
        let opened = ToPage::Open {
            message: answer,
            port: is_with_port,
            direct: None,
        };
        assert_eq!(todo[0], Act::Page(opened));
        assert_eq!(todo[1], Act::Wish(Wish::Connected(true)));
        assert_eq!(todo.last(), Some(&Act::Wish(Wish::Admit)));
    }
}

#[test]
fn a_connection_is_refused_where_it_cannot_be() {
    let code = |page| {
        let todo = say(&mut Game::new(page, false), &open(false));
        let [Act::Page(ToPage::Tell { message })] = todo.as_slice() else {
            panic!("{todo:?}");
        };
        message["code"].clone()
    };
    let mut outside = page();
    outside.is_in_call = false;
    assert_eq!(code(outside), "closed");
    let mut plain = page();
    plain.features.is_realtime = false;
    assert_eq!(code(plain), "not_permitted");
}

#[test]
fn who_asks_again_keeps_the_connection() {
    let mut game = game();
    connect(&mut game);
    let todo = say(&mut game, &open(false));
    assert!(!todo.contains(&Act::HangUp), "{todo:?}");
    // A port that is asked for is a new one, so everything starts over.
    let todo = say(&mut game, &open(true));
    assert_eq!(todo[0], Act::HangUp);
    assert_eq!(todo[1], Act::Page(ToPage::Shut));
}

#[test]
fn messages_go_both_ways_with_their_bytes() {
    let mut game = game();
    connect(&mut game);
    let send = json!({ "type": "game:realtime_send", "to": "all", "channel": "fast" });
    game.said(Speaker::Game, &send.to_string(), Some(vec![5, 6]), NOW);
    assert_eq!(all(&mut game), [Act::Send(vec![1, 255, 5, 6], Way::Fast)]);

    game.receive(&[1, 1, 7], Way::Fast, NOW);
    let Some(Act::Page(message)) = all(&mut game).pop() else {
        panic!("nothing arrives");
    };
    let (json, bytes) = message.write();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        json,
        json!({
            "do": "pass",
            "message": { "type": "host:realtime_message", "from": "2", "channel": "fast" },
        })
    );
    assert_eq!(bytes, Some(vec![7]));
}

#[test]
fn a_page_that_starts_over_has_no_connection_any_more() {
    let mut game = game();
    connect(&mut game);
    let todo = say(&mut game, &json!({ "type": "game:ready" }));
    assert!(todo.contains(&Act::HangUp));
    assert!(todo.contains(&Act::Wish(Wish::Connected(false))));
    assert!(!game.needs_ticks());

    let send = json!({ "type": "game:realtime_send", "to": "all", "channel": "fast", "data": "x" });
    let error = Heard::Error {
        code: Trouble::Closed,
    };
    assert_eq!(
        say(&mut game, &send),
        [Act::Page(ToPage::Pass { message: error })]
    );
}

#[test]
fn players_are_connected_directly_only_where_that_is_allowed() {
    let signal = json!({ "to": "2", "signal": { "type": "ready" } }).to_string();
    let mut plain = game();
    connect(&mut plain);
    plain.receive(b"\x04\x01{}", Way::Reliable, NOW);
    assert_eq!(all(&mut plain), []);

    let mut page = page();
    page.features.is_direct = true;
    let mut direct = Game::new(page, false);
    let todo = say(&mut direct, &open(false));
    assert!(matches!(&todo[0], Act::Page(ToPage::Open { direct: Some(id), .. }) if id == "1"));
    connect(&mut direct);
    direct.said(Speaker::Page, &signal, None, NOW);
    assert_eq!(
        all(&mut direct),
        [Act::Send(
            b"\x04\x01{\"type\":\"ready\"}".to_vec(),
            Way::Reliable
        )]
    );
    // The game itself cannot say that.
    direct.said(Speaker::Game, &signal, None, NOW);
    assert_eq!(all(&mut direct), []);
}
