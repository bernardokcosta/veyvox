//! Two people in a call on a real server: the rules of `veyvox-call`, the connection of
//! `veyvox-client` and WebRTC, with a tone and a picture in place of devices.
//!
//! Needs a server with media, where anybody can sign up:
//! `VEYVOX_CALL_SERVER=http://localhost:3000 cargo test -p veyvox-rtc --test call -- --ignored`
//!
//! It uses the codecs of the graphics card, if there are any. With `VEYVOX_CALL_SOFTWARE` set,
//! only those of WebRTC.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test that cannot go on has failed"
)]

mod people;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use veyvox_call::{
    engine::Counters,
    quality::ScreenCodec,
    session::{Connection, Session},
};
use veyvox_client::link::http_client;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::media::Source;
use veyvox_rtc::{Remote, Rtc};

use self::people::{BRIGHTNESS, Came, LOUDNESS, NoCodecs, Person, SCREEN, play};

async fn ask(origin: &str, path: &str, token: Option<&str>, body: Value) -> Value {
    let mut request = http_client()
        .unwrap()
        .post(format!("{origin}/api{path}"))
        .json(&body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.unwrap();
    assert!(response.status().is_success(), "{path}: {response:?}");
    response.json().await.unwrap_or_default()
}

/// Both do what there is to do until something is so.
async fn until(what: &str, people: &mut [Person; 2], is_so: impl Fn(&[Person; 2]) -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !is_so(people) {
        assert!(Instant::now() < end, "never: {what}: {:?}", report(people));
        for person in people.iter_mut() {
            person.live().await;
        }
    }
}

type Seen = (Connection, HashMap<Remote, Came>, Option<Counters>);

fn report(people: &[Person; 2]) -> Vec<Seen> {
    let of = |person: &Person| {
        let saw = person.saw.0.lock().unwrap().clone();
        (person.session.connection(), saw, person.counters)
    };
    people.iter().map(of).collect()
}

fn hears(person: &Person, other: &Person) -> bool {
    let came = person.saw.of(Remote {
        user_id: other.id,
        source: Source::Microphone,
    });
    came.pieces > 50 && came.loudness > LOUDNESS / 2.0
}

fn sees(person: &Person, other: &Person, source: Source) -> bool {
    let came = person.saw.of(Remote {
        user_id: other.id,
        source,
    });
    // On a busy computer the estimate of how much room there is can be low for long, so a
    // smaller form is as good. The report at the end says which it was.
    let is_form = came
        .size
        .is_some_and(|size| [1, 2, 4].contains(&(SCREEN.width / size.width)));
    came.pictures > 10 && is_form && came.brightness.abs_diff(BRIGHTNESS) < 8
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server with media: see the top of the file"]
async fn two_people_hear_and_see_each_other() {
    let is_software = std::env::var_os("VEYVOX_CALL_SOFTWARE").is_some();
    let codecs = if is_software {
        Arc::new(NoCodecs)
    } else {
        veyvox_video::codecs()
    };
    let rtc = Rtc::new(codecs);
    play();
    for codec in [ScreenCodec::Vp9, ScreenCodec::H264, ScreenCodec::H265] {
        call(&rtc, codec).await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one call from its beginning to its end"
)]
async fn call(rtc: &Rtc, codec: ScreenCodec) {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_default())
        .with_test_writer()
        .try_init();
    let origin = std::env::var("VEYVOX_CALL_SERVER").expect("the address of a server");
    let names = [0, 1].map(|index| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
        format!("caller{index}{now}")
    });
    let sign_up = async |name: &str| {
        let who = json!({
            "username": name, "password": "correct horse battery", "acceptedTerms": { "veyvox": 1 },
        });
        ask(&origin, "/auth/register", None, who).await
    };
    let accounts = [sign_up(&names[0]).await, sign_up(&names[1]).await];
    let [alice, bob] = [0, 1].map(|index: usize| accounts[index]["token"].as_str());

    let space = ask(&origin, "/spaces", alice, json!({ "name": "Club" })).await;
    let space = space["id"].as_str().or(space["space"]["id"].as_str());
    let path = format!("/spaces/{}", space.unwrap());
    let room = json!({ "name": "talk", "type": "voice" });
    let room = ask(&origin, &format!("{path}/channels"), alice, room).await;
    let room = room.get("channel").unwrap_or(&room)["id"].clone();
    let room: ConversationId = serde_json::from_value(room).unwrap();
    let invite = ask(&origin, &format!("{path}/invite"), alice, json!({})).await;
    let code = invite.get("inviteCode").or(invite.get("code")).unwrap();
    ask(&origin, "/spaces/join", bob, json!({ "inviteCode": code })).await;

    let mut people = accounts
        .each_ref()
        .map(|it| Person::new(rtc, &origin, it, codec));

    for person in &mut people {
        person.act(|session, now| session.join(room, now));
    }
    until("both hear each other", &mut people, |[alice, bob]| {
        hears(alice, bob) && hears(bob, alice)
    })
    .await;

    // The tone is still the same one.
    people[0].saw.forget();
    until("a second of sound", &mut people, |[alice, bob]| {
        let came = alice.saw.of(Remote {
            user_id: bob.id,
            source: Source::Microphone,
        });
        came.pieces >= 100
    })
    .await;
    let heard = people[0].saw.of(Remote {
        user_id: people[1].id,
        source: Source::Microphone,
    });
    let per_second = heard.crossings * 100 / heard.pieces;
    assert!((800..=960).contains(&per_second), "{heard:?}");

    // Bob's camera, first in full and then small.
    let bob = people[1].id;
    people[1].act(Session::toggle_camera);
    people[0].act(|session, now| {
        session.set_drawn([((bob, Source::Camera), SCREEN.width)].into(), now);
    });
    until("Alice sees Bob", &mut people, |[alice, bob]| {
        sees(alice, bob, Source::Camera)
    })
    .await;

    // Alice shares, Bob watches.
    people[0].act(|session, now| session.stage_screen(Some("screen:0".to_owned()), now));
    people[0].act(Session::start_sharing);
    let sharer = people[0].id;
    until("the share is known", &mut people, |[_, bob]| {
        bob.session.shares(sharer)
    })
    .await;
    people[1].act(|session, now| session.watch_share(sharer, true, now));
    people[1].act(|session, now| {
        session.set_drawn([((sharer, Source::Screen), SCREEN.width)].into(), now);
    });
    until("Bob sees it", &mut people, |[alice, bob]| {
        sees(bob, alice, Source::Screen)
    })
    .await;

    // It is measured.
    until("counters", &mut people, |[alice, bob]| {
        let is_sent = alice.counters.is_some_and(|it| it.picture_bytes > 0);
        is_sent && bob.counters.is_some_and(|it| it.received > 0)
    })
    .await;

    // It ends, and the sound goes on. Then it begins again, over a section that was closed.
    people[0].act(Session::stop_sharing);
    until("the share is gone", &mut people, |[_, bob]| {
        !bob.session.shares(sharer)
    })
    .await;
    for person in &people {
        person.saw.forget();
    }
    until("both still hear each other", &mut people, |[alice, bob]| {
        hears(alice, bob) && hears(bob, alice)
    })
    .await;
    people[0].act(|session, now| session.stage_screen(Some("screen:0".to_owned()), now));
    people[0].act(Session::start_sharing);
    until("the second share is known", &mut people, |[_, bob]| {
        bob.session.shares(sharer)
    })
    .await;
    people[1].act(|session, now| session.watch_share(sharer, true, now));
    until("Bob sees the second", &mut people, |[alice, bob]| {
        sees(bob, alice, Source::Screen)
    })
    .await;

    // Another way to the server.
    for person in &mut people {
        person.act(Session::network_changed);
        person.saw.forget();
    }
    until("both hear after a restart", &mut people, |[alice, bob]| {
        hears(alice, bob) && hears(bob, alice) && sees(bob, alice, Source::Screen)
    })
    .await;

    for person in &mut people {
        person.act(Session::leave);
        assert_eq!(person.session.connection(), Connection::None);
    }
    println!("{:?}", report(&people));
}
