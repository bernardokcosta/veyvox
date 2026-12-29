//! People who join a voice channel and stay for a while, to look at a call in the app. The
//! first has a camera, and the last shares a screen.
//!
//! `VEYVOX_CALL_SERVER` is the server, `VEYVOX_CALL_ROOM` the id of the channel,
//! `VEYVOX_CALL_TOKENS` who they are, with spaces in between, and `VEYVOX_CALL_SECONDS` for
//! how long. With `VEYVOX_CALL_DIRECT` the first calls somebody in a direct conversation.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test that cannot go on has failed"
)]

mod people;

use std::{
    env,
    time::{Duration, Instant},
};

use serde_json::json;
use veyvox_call::{quality::ScreenCodec, session::Session};
use veyvox_client::{Token, api::Api, link::http_client};
use veyvox_domain::ids::ConversationId;
use veyvox_rtc::Rtc;

use self::people::{Person, play};

fn setting(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} says it"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "only to look at a call in the app: see the top of the file"]
async fn guests_stay_for_a_while() {
    let origin = setting("VEYVOX_CALL_SERVER");
    let room: ConversationId = setting("VEYVOX_CALL_ROOM").parse().unwrap();
    let tokens = setting("VEYVOX_CALL_TOKENS");
    let stay = Duration::from_secs(setting("VEYVOX_CALL_SECONDS").parse().unwrap());

    let rtc = Rtc::new(veyvox_video::codecs());
    play();
    let mut guests = Vec::new();
    for token in tokens.split_whitespace() {
        let api = Api::new(http_client().unwrap(), origin.parse().unwrap());
        let api = api.signed_in(Token::new(token.to_owned()));
        let account = json!({ "token": token, "user": api.me().await.unwrap() });
        let mut guest = Person::new(&rtc, &origin, &account, ScreenCodec::Vp9);
        if env::var_os("VEYVOX_CALL_DIRECT").is_some() {
            // Unlike a seat, a call is not asked for again once there is a connection.
            let connected = Instant::now() + Duration::from_secs(1);
            while Instant::now() < connected {
                guest.live().await;
            }
            guest.act(|session, _| session.call(room, false));
        } else {
            guest.act(|session, now| session.join(room, now));
        }
        guests.push(guest);
    }

    let end = Instant::now() + stay;
    let mut are_shown = false;
    while Instant::now() < end {
        for guest in &mut guests {
            guest.live().await;
        }
        let are_there = guests
            .iter()
            .all(|guest| guest.session.connection() == veyvox_call::session::Connection::Connected);
        if are_there && !are_shown {
            are_shown = true;
            guests.first_mut().unwrap().act(Session::toggle_camera);
            let last = guests.last_mut().unwrap();
            last.act(|session, now| session.stage_screen(Some("screen:0".to_owned()), now));
            last.act(Session::start_sharing);
            println!("everybody is there");
        }
    }
    for guest in &mut guests {
        guest.act(Session::leave);
    }
}
