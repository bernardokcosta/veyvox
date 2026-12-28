//! Players who only reach each other.

use std::time::Duration;

use tokio::{net::UdpSocket, time::timeout};
use veyvox_protocol::play::ToPlay;

use crate::support::{FAST, Play, RELIABLE, user};

const EVERYBODY: u8 = 255;

#[tokio::test]
async fn players_reach_each_other_both_ways() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let mut alice = play.enter(1, 10).await;
    assert_eq!(alice.roster().await.seat, 0);
    let mut bob = play.enter(1, 11).await;
    assert_eq!(bob.roster().await.seat, 1);
    let roster = alice.roster().await;
    assert_eq!(roster.players.len(), 2);
    assert_eq!(roster.ticks_per_second, None);

    alice.send(&[1, EVERYBODY, 7]);
    assert_eq!(bob.receive().await.as_ref(), [1, 0, 7]);

    bob.write(&[1, 0, 8, 9]).await;
    assert_eq!(alice.read().await.unwrap(), [1, 1, 8, 9]);
}

#[tokio::test]
async fn what_a_message_carries_is_said_to_whoever_gets_it() {
    const TEXT: u8 = 3;
    const SIGNAL: u8 = 4;
    let mut play = Play::start().await;
    play.open(1, None).await;
    let alice = play.enter(1, 10).await;
    let bob = play.enter(1, 11).await;

    alice.send(&[TEXT, 1, b'a']);
    alice.send(&[SIGNAL, 1, b'b']);

    assert_eq!(bob.receive().await.as_ref(), [TEXT, 0, b'a']);
    assert_eq!(bob.receive().await.as_ref(), [SIGNAL, 0, b'b']);
}

#[tokio::test]
async fn a_fast_message_too_large_for_the_network_still_arrives() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let mut alice = play.enter(1, 10).await;
    alice.roster().await;
    let mut relayed = play.enter_relayed(1, 11).await;
    relayed.receive().await;
    alice.roster().await;

    let mut message = vec![1, EVERYBODY];
    message.resize(2 + veyvox_play::MAX_FAST, 7);
    relayed.send(FAST, &message).await;

    // Whether it fits depends on what the connection has found out by now.
    let heard = alice.hear().await;
    assert_eq!(heard[..2], [1, 1]);
    assert_eq!(heard.len(), message.len());
}

#[tokio::test]
async fn players_learn_their_own_address() {
    let play = Play::start().await;
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let question = [
        0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    ];

    socket
        .send_to(&question, ("127.0.0.1", play.stun_port))
        .await
        .unwrap();
    let mut answer = [0; 64];
    let length = timeout(Duration::from_secs(10), socket.recv(&mut answer))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(length, 32);
    let told = u16::from_be_bytes([answer[26] ^ 0x21, answer[27] ^ 0x12]);
    assert_eq!(told, port);
}

#[tokio::test]
async fn a_message_reaches_only_those_it_is_for() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    play.open(2, None).await;
    let alice = play.enter(1, 10).await;
    let bob = play.enter(1, 11).await;
    let carol = play.enter(1, 12).await;
    let elsewhere = play.enter(2, 13).await;

    alice.send(&[1, 1, 1]);
    alice.send(&[1, EVERYBODY, 2]);
    elsewhere.send(&[1, EVERYBODY, 3]);
    bob.send(&[1, EVERYBODY, 4]);

    assert_eq!(bob.receive().await.as_ref(), [1, 0, 1]);
    assert_eq!(bob.receive().await.as_ref(), [1, 0, 2]);
    let mut heard = [carol.receive().await[2], carol.receive().await[2]];
    heard.sort_unstable();
    assert_eq!(heard, [2, 4]);
    assert_eq!(alice.receive().await.as_ref(), [1, 1, 4]);
}

#[tokio::test]
async fn a_ticket_is_good_once() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let ticket = play.admit(1, 10).await;

    assert!(play.try_enter("another").await.is_none());
    assert!(play.try_enter(&ticket).await.is_some());
    assert!(play.try_enter(&ticket).await.is_none());
}

#[tokio::test]
async fn whoever_comes_back_has_the_same_seat() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let alice = play.enter(1, 10).await;
    let mut bob = play.enter(1, 11).await;
    assert_eq!(bob.roster().await.players.len(), 2);

    drop(alice);
    let left = bob.roster().await;
    assert!(!left.players[0].connected);

    let mut alice = play.enter(1, 10).await;
    assert_eq!(alice.roster().await.seat, 0);
    let back = bob.roster().await;
    assert!(back.players[0].connected);
}

#[tokio::test]
async fn a_second_device_takes_over() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let first = play.enter(1, 10).await;

    let mut second = play.enter(1, 10).await;

    first.end().await;
    let roster = second.roster().await;
    assert_eq!((roster.seat, roster.players.len()), (0, 1));
    assert!(roster.players[0].connected);
}

#[tokio::test]
async fn whoever_is_taken_out_is_gone_and_their_ticket_too() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let alice = play.enter(1, 10).await;
    let ticket = play.admit(1, 10).await;

    play.tell(ToPlay::Remove {
        arena: 1,
        player: user(10),
    })
    .await;

    alice.end().await;
    assert!(play.try_enter(&ticket).await.is_none());
}

#[tokio::test]
async fn everybody_goes_when_the_room_closes() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let alice = play.enter(1, 10).await;
    let ticket = play.admit(1, 11).await;

    play.tell(ToPlay::Close { arena: 1 }).await;

    alice.end().await;
    assert!(play.try_enter(&ticket).await.is_none());
}

#[tokio::test]
async fn a_player_without_udp_plays_with_the_others() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let mut alice = play.enter(1, 10).await;
    alice.roster().await;
    let mut bob = play.enter_relayed(1, 11).await;
    assert_eq!(bob.receive().await[..2], [RELIABLE, 2]);
    alice.roster().await;

    bob.send(FAST, &[1, 0, 5]).await;
    assert_eq!(alice.receive().await.as_ref(), [1, 1, 5]);
    bob.send(RELIABLE, &[1, 0, 6]).await;
    assert_eq!(alice.read().await.unwrap(), [1, 1, 6]);

    alice.send(&[1, 1, 7]);
    assert_eq!(bob.receive().await, [FAST, 1, 0, 7]);
    alice.write(&[1, 1, 8]).await;
    assert_eq!(bob.receive().await, [RELIABLE, 1, 0, 8]);
}

#[tokio::test]
async fn a_ping_comes_back_with_the_time_of_the_server() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let alice = play.enter(1, 10).await;

    alice.send(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);

    let pong = alice.receive().await;
    assert_eq!(pong[..9], [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(pong.len(), 17);
}

#[tokio::test]
async fn a_reliable_message_without_sense_ends_the_connection() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let mut alice = play.enter(1, 10).await;

    alice.write(&[9, 9, 9]).await;

    alice.end().await;
}

#[tokio::test]
async fn a_frame_that_is_too_long_ends_the_connection() {
    let mut play = Play::start().await;
    play.open(1, None).await;
    let mut alice = play.enter(1, 10).await;

    alice.write(&vec![1; 17 * 1024]).await;

    alice.end().await;
}
