//! What somebody sees and hears who watches a screen on which nothing happened and then much does.
//! A measurement, with the codecs of this computer.
//!
//! Needs a server with media, where anybody can sign up, see `call.rs`:
//! `VEYVOX_CALL_SERVER=http://localhost:3000 cargo test -p veyvox-rtc --test moving -- --ignored --nocapture`
//!
//! The server should sit behind a narrow connection, or there is little to see:
//! `docs/systems/voice.md` says how that was made.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test that cannot go on has failed"
)]

mod people;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use veyvox_call::{quality::ScreenCodec, session::Session};
use veyvox_client::link::http_client;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::media::Source;
use veyvox_rtc::{Remote, Rtc};
use veyvox_video::{MemoryPicture, Picture, Size};

use self::people::{Arrival, Film, Person, play};

const SCREEN: Size = Size::new(1_920, 1_080);
/// In pieces of 10 ms: so long nothing happens, and then it moves for the rest of a round.
const STILL: u32 = 300;
const ROUND: u32 = 900;
const ROUNDS: u32 = 4;
/// At the beginning of each second of movement the middle of the screen is white for so long and
/// a tone is heard.
const SIGNAL: u32 = 10;

/// How long a screen has been moving at a time.
fn moving(piece: u32) -> Option<u32> {
    (piece % ROUND).checked_sub(STILL)
}

fn is_signal(piece: u32) -> bool {
    moving(piece).is_some_and(|since| since % 100 < SIGNAL)
}

/// A page with small things on it that is scrolled.
fn page() -> Film {
    /// Lines it goes on with each picture.
    const SPEED: u32 = 18;
    const LENGTH: u32 = 4_000;
    /// Side of the small things.
    const SIDE: u32 = 3;
    /// Side of what is white at times.
    const SPOT: u32 = 200;

    let mut dice = 1_u32;
    let things: Vec<u8> = (0..=LENGTH / SIDE * (SCREEN.width / SIDE + 1))
        .map(|_| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            60 + (dice >> 26) as u8
        })
        .collect();
    let paper: Vec<u8> = (0..LENGTH * SCREEN.width)
        .map(|index| {
            let (x, y) = (index % SCREEN.width / SIDE, index / SCREEN.width / SIDE);
            things[(y * (SCREEN.width / SIDE) + x) as usize]
        })
        .collect();

    let show = move |piece: u32, size: Size| {
        // 60 pictures a second, of pieces of which there are 100.
        let number = |piece: u32| piece * 6 / 10;
        let still = piece % ROUND % 100 == 0 || piece % ROUND < 50;
        let is_new = piece == 0 || number(piece) != number(piece - 1);
        if !is_new || (moving(piece).is_none() && !still) {
            return None;
        }

        let scrolled = piece / ROUND * 100 + moving(piece).map_or(0, |since| number(since) + 1);
        let first = scrolled * SPEED % (LENGTH - SCREEN.height);
        let (width, from) = (size.width as usize, SCREEN.width as usize);
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        let lines = paper.chunks(from).skip(first as usize);
        for (to, line) in planes.y.chunks_mut(planes.y_stride).zip(lines) {
            to[..width].copy_from_slice(&line[..width]);
        }
        let light = if is_signal(piece) { 235 } else { 20 };
        let (left, top) = ((size.width - SPOT) / 2, (size.height - SPOT) / 2);
        for line in planes
            .y
            .chunks_mut(planes.y_stride)
            .skip(top as usize)
            .take(SPOT as usize)
        {
            line[left as usize..][..SPOT as usize].fill(light);
        }
        planes.u.fill(128);
        planes.v.fill(128);
        Some(Arc::new(picture) as Arc<dyn Picture>)
    };
    Film {
        size: SCREEN,
        show: Box::new(show),
        sound: Box::new(is_signal),
    }
}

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

/// Two people in a room for calls.
async fn meet(rtc: &Rtc, codec: ScreenCodec) -> [Person; 2] {
    let origin = std::env::var("VEYVOX_CALL_SERVER").expect("the address of a server");
    let sign_up = async |name: &str| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
        let who = json!({
            "username": format!("{name}{now}"), "password": "correct horse battery",
            "acceptedTerms": { "veyvox": 1 },
        });
        ask(&origin, "/auth/register", None, who).await
    };
    let accounts = [sign_up("moving").await, sign_up("watching").await];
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
    people
}

async fn live(people: &mut [Person; 2], end: Instant) {
    let (mut next, mut last) = (Instant::now(), None);
    while Instant::now() < end {
        if Instant::now() >= next {
            next += Duration::from_secs(1);
            let now = people[0].counters.unwrap_or_default();
            let before = last.replace(now).unwrap_or(now);
            tracing::info!(
                upload = now.upload_kbps,
                sent = (now.picture_bytes.saturating_sub(before.picture_bytes)) / 125,
                given = now.share_given.saturating_sub(before.share_given),
                shown = now.share_shown.saturating_sub(before.share_shown),
                encode = now.share_encode_ms.saturating_sub(before.share_encode_ms),
                lost = now.sent_lost_percent,
                "who shares"
            );
        }
        for person in people.iter_mut() {
            person.live().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement that needs a server with media: see the top of the file"]
async fn a_screen_that_begins_to_move() {
    let codec = match std::env::var("VEYVOX_CALL_CODEC").as_deref() {
        Ok("h265") => ScreenCodec::H265,
        Ok("vp9") => ScreenCodec::Vp9,
        _ => ScreenCodec::H264,
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_default())
        .with_test_writer()
        .try_init();
    let rtc = Rtc::new(veyvox_video::codecs());
    play();
    let mut people = meet(&rtc, codec).await;
    let start = people[0].show(page());
    live(&mut people, Instant::now() + Duration::from_secs(2)).await;

    people[0].act(|session, now| session.stage_screen(Some("screen:0".to_owned()), now));
    people[0].act(Session::start_sharing);
    let sharer = people[0].id;
    let end = Instant::now() + Duration::from_secs(10);
    while !people[1].session.shares(sharer) {
        assert!(Instant::now() < end, "nobody shares");
        live(&mut people, Instant::now() + Duration::from_millis(50)).await;
    }
    people[1].act(|session, now| session.watch_share(sharer, true, now));
    people[1].act(|session, now| {
        session.set_drawn([((sharer, Source::Screen), SCREEN.width)].into(), now);
    });

    // From the beginning of a round on, when the connection knows how much room there is.
    let round = Duration::from_millis(10) * ROUND;
    let first = start.elapsed().as_millis().div_ceil(round.as_millis()) + 1;
    let first = u32::try_from(first).unwrap();
    live(&mut people, start + round * (first + ROUNDS)).await;

    let all = people[1].saw.1.lock().unwrap().clone();
    let of = |source| {
        let remote = Remote {
            user_id: sharer,
            source,
        };
        let is_his = move |one: &&Arrival| one.remote == remote;
        all.iter().filter(is_his).copied().collect::<Vec<_>>()
    };
    let (pictures, sound) = (of(Source::Screen), of(Source::ScreenAudio));
    for number in first..first + ROUNDS {
        let begins = start + round * number + Duration::from_millis(10) * STILL;
        tell(&pictures, &sound, begins);
    }
    println!("{:?}", people[0].counters);
}

/// What came of one time in which the screen moved.
fn tell(pictures: &[Arrival], sound: &[Arrival], begins: Instant) {
    let seconds = (ROUND - STILL) / 100;
    let second = |number: u32| begins + Duration::from_secs(number.into());
    let between = |all: &[Arrival], from: Instant, to: Instant| {
        let is_in = |one: &&Arrival| (from..to).contains(&one.at);
        all.iter().filter(is_in).copied().collect::<Vec<_>>()
    };

    let seen = between(pictures, begins, second(seconds));
    let rate: Vec<usize> = (0..seconds)
        .map(|number| between(pictures, second(number), second(number + 1)).len())
        .collect();
    let times = std::iter::once(begins).chain(seen.iter().map(|one| one.at));
    let times: Vec<Instant> = times.chain([second(seconds)]).collect();
    let gaps = times.windows(2).map(|two| two[1] - two[0]);
    let longest = gaps.max().unwrap_or_default();

    let ms = |time: Duration| i64::try_from(time.as_millis()).unwrap();
    let late = |all: &[Arrival], number: u32| {
        let all = between(all, second(number), second(number + 1));
        all.iter()
            .find(|one| one.is_signal)
            .map(|one| ms(one.at - second(number)))
    };
    let late: Vec<(Option<i64>, Option<i64>)> = (0..seconds)
        .map(|number| (late(pictures, number), late(sound, number)))
        .collect();
    let size = seen.last().and_then(|one| one.size);
    println!(
        "pictures a second {rate:?}, still for {} ms at most, picture and sound late by {late:?} \
         ms, {size:?}",
        longest.as_millis()
    );
}
