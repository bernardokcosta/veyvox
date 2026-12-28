//! The WebSocket: signing in, `ready`, breaking and coming back.

use crate::common::{Socket, TestServer};
use serde_json::{Value, json};

#[tokio::test]
async fn a_client_gets_everything_it_needs_when_it_connects() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let socket = alice.connect().await;

    let ready = &socket.ready;
    assert_eq!(
        (&ready["user"]["id"], &ready["user"]["status"]),
        (&json!(alice.id), &json!("online"))
    );
    for list in [
        "spaces",
        "dmChannels",
        "folders",
        "readStates",
        "activeCalls",
        "sidebarDms",
    ] {
        assert_eq!(ready[list], json!([]), "{list}");
    }
    assert_eq!(ready["voiceStates"], json!({}));
    assert!(ready["session"].is_string());
}

#[tokio::test]
async fn a_client_that_does_not_say_who_it_is_is_sent_away() {
    let server = TestServer::start().await;

    for hello in [
        json!({ "type": "auth", "token": "nonsense" }),
        json!({ "type": "ping" }),
        json!("hello"),
    ] {
        let mut socket = Socket::open(server.address).await;
        socket.send(&hello).await;

        assert_eq!(
            socket.next().await.unwrap()["code"],
            "unauthorized",
            "{hello}"
        );
        assert_eq!(socket.next().await, None, "{hello}");
    }
}

#[tokio::test]
async fn a_client_that_comes_back_gets_what_it_missed() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let mut socket = alice.connect().await;
    let mut other = alice.connect().await;
    socket.drain().await;
    let (session, seen) = (socket.ready["session"].clone(), socket.seen);

    socket.cut();
    other
        .send(&json!({ "type": "presence_update", "status": "dnd" }))
        .await;
    other.wait_for("presence_update").await;
    let mut back = Socket::open(server.address).await;
    back.send(&json!({ "type": "resume", "token": alice.token, "session": session, "seen": seen }))
        .await;

    assert_eq!(back.next().await.unwrap()["type"], "resumed");
    let missed = back.next().await.unwrap();
    assert_eq!(
        (&missed["type"], &missed["status"]),
        (&json!("presence_update"), &json!("dnd"))
    );
}

#[tokio::test]
async fn a_session_that_is_gone_starts_over() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let bob = server.person("bob").await;
    let of_bob = bob.connect().await.ready["session"].clone();

    for session in [json!("nonsense"), of_bob] {
        let mut socket = Socket::open(server.address).await;
        socket
            .send(&json!({ "type": "resume", "token": alice.token, "session": session, "seen": 0 }))
            .await;

        let first = socket.next().await.unwrap();
        assert_eq!(
            (&first["type"], &first["user"]["id"]),
            (&json!("ready"), &json!(alice.id))
        );
    }
}

#[tokio::test]
async fn a_status_is_kept_for_the_next_time() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let mut socket = alice.connect().await;
    socket
        .send(&json!({ "type": "presence_update", "status": "idle" }))
        .await;
    socket.drain().await;

    assert_eq!(alice.connect().await.ready["user"]["status"], "idle");
}

#[tokio::test]
async fn what_somebody_does_is_shown_and_ends_with_the_client_that_said_it() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let mut watcher = alice.connect().await;
    let mut player = alice.connect().await;
    watcher.drain().await;

    player.send(&json!({ "type": "activity_update", "activities": [{ "type": "playing", "name": "Chess" }] })).await;
    let started = watcher.wait_for("presence_update").await;
    player.cut();
    let ended = watcher.wait_for("presence_update").await;

    assert_eq!(
        started["activities"],
        json!([{ "type": "playing", "name": "Chess" }])
    );
    assert_eq!(
        (&ended["status"], &ended["activities"]),
        (&json!("online"), &json!([]))
    );
}

#[tokio::test]
async fn an_event_that_makes_no_sense_is_refused_and_the_connection_stays() {
    let server = TestServer::start().await;
    let mut socket = server.person("alice").await.connect().await;

    socket.send(&json!({ "type": "dance" })).await;

    assert_eq!(socket.wait_for("error").await["code"], "validation_failed");
    assert_eq!(socket.drain().await, Vec::<Value>::new());
}
