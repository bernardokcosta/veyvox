//! Games that are calculated here.

use std::{path::PathBuf, time::Duration};

use rstest::rstest;
use serde_json::json;
use tempfile::TempDir;
use tokio::time::Instant;
use veyvox_protocol::play::{FromPlay, Simulation, ToPlay};

use crate::support::{Play, user};

/// Counts ticks and sends the number to everybody with each, repeats what players say to
/// them alone, and tells the server its setup.
const COUNTER: &str = r#"(module
    (import "veyvox" "send" (func $send (param i32 i32 i32 i32)))
    (import "veyvox" "say" (func $say (param i32 i32)))
    (memory (export "memory") 2)
    (func (export "allocate") (param i32) (result i32) (i32.const 1024))
    (func (export "start") (param i32 i32) (call $say (local.get 0) (local.get 1)))
    (func (export "enter") (param i32 i32 i32)
        (call $send (local.get 0) (i32.const 1) (local.get 1) (local.get 2)))
    (func (export "leave") (param i32))
    (func (export "message") (param i32 i32 i32 i32)
        (call $send (local.get 0) (i32.const 1) (local.get 2) (local.get 3)))
    (func (export "hear") (param i32 i32) (call $say (local.get 0) (local.get 1)))
    (func (export "tick")
        (i32.store (i32.const 0) (i32.add (i32.load (i32.const 0)) (i32.const 1)))
        (call $send (i32.const 255) (i32.const 0) (i32.const 0) (i32.const 4))))"#;

/// A game that does `tick`, with the parts it needs around it.
fn game(tick: &str) -> String {
    format!(
        r#"(module
            (import "veyvox" "send" (func $send (param i32 i32 i32 i32)))
            (import "veyvox" "say" (func $say (param i32 i32)))
            (memory (export "memory") 1)
            (func (export "allocate") (param i32) (result i32) (i32.const 1024))
            (func (export "start") (param i32 i32))
            (func (export "enter") (param i32 i32 i32))
            (func (export "leave") (param i32))
            (func (export "message") (param i32 i32 i32 i32))
            (func (export "tick") {tick}))"#
    )
}

struct File {
    _directory: TempDir,
    path: PathBuf,
}

fn module(text: &str) -> File {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("rules.wasm");
    std::fs::write(&path, wat::parse_str(text).unwrap()).unwrap();
    File {
        _directory: directory,
        path,
    }
}

fn simulation(file: &File) -> Simulation {
    Simulation {
        module: file.path.clone(),
        setup: json!({ "map": "yard" }),
    }
}

#[tokio::test]
async fn a_game_runs_128_times_a_second() {
    let file = module(COUNTER);
    let mut play = Play::start().await;
    play.open(1, Some(simulation(&file))).await;
    let mut alice = play.enter(1, 10).await;
    assert_eq!(alice.roster().await.ticks_per_second, Some(128));

    let tick = |message: &[u8]| {
        assert_eq!(message[..2], [1, 254]);
        u32::from_le_bytes(message[2..6].try_into().unwrap())
    };
    let first = tick(&alice.receive().await);
    let start = Instant::now();
    let mut last = first;
    while last < first + 128 {
        last = tick(&alice.receive().await);
    }

    let took = start.elapsed();
    assert!(
        took > Duration::from_millis(900) && took < Duration::from_millis(1400),
        "{took:?} for a second"
    );
}

#[tokio::test]
async fn a_game_hears_the_players_and_answers() {
    let file = module(COUNTER);
    let mut play = Play::start().await;
    play.open(1, Some(simulation(&file))).await;
    let setup = FromPlay::Said {
        arena: 1,
        message: json!({ "map": "yard" }),
    };
    assert_eq!(play.news().await, setup);

    let mut alice = play.enter(1, 10).await;
    alice.roster().await;
    let id = user(10).to_string();
    assert_eq!(
        alice.read().await.unwrap(),
        [&[1, 254], id.as_bytes()].concat()
    );

    alice.write(&[1, 254, 42]).await;
    assert_eq!(alice.read().await.unwrap(), [1, 254, 42]);
}

#[tokio::test]
async fn both_parts_of_a_game_talk_to_each_other() {
    let file = module(COUNTER);
    let mut play = Play::start().await;
    play.open(1, Some(simulation(&file))).await;
    play.news().await;

    let message = json!({ "round": 2 });
    play.tell(ToPlay::Tell {
        arena: 1,
        message: message.clone(),
    })
    .await;

    assert_eq!(play.news().await, FromPlay::Said { arena: 1, message });
}

#[rstest]
#[case::it_gives_up("unreachable", "unreachable")]
#[case::it_never_ends("(loop (br 0))", "interrupt")]
#[case::it_reads_outside_its_memory(
    "(call $send (i32.const 255) (i32.const 0) (i32.const 65530) (i32.const 100))",
    "outside the memory"
)]
#[case::it_sends_too_much_at_once(
    "(call $send (i32.const 255) (i32.const 0) (i32.const 0) (i32.const 1201))",
    "1200 are allowed"
)]
#[case::it_talks_to_a_seat_that_does_not_exist(
    "(call $send (i32.const 64) (i32.const 0) (i32.const 0) (i32.const 1))",
    "no seat 64"
)]
#[case::it_tells_the_server_nonsense("(call $say (i32.const 0) (i32.const 1))", "no JSON")]
#[tokio::test]
async fn a_game_that_fails_ends_and_only_that_one(#[case] tick: &str, #[case] why: &str) {
    let broken = module(&game(tick));
    let good = module(COUNTER);
    let mut play = Play::start().await;
    play.open(1, Some(simulation(&broken))).await;
    let alice = play.enter(1, 10).await;

    let FromPlay::Failed { arena: 1, reason } = play.news().await else {
        panic!("it did not fail")
    };
    assert!(reason.contains(why), "{reason}");
    alice.end().await;

    play.open(2, Some(simulation(&good))).await;
    let bob = play.enter(2, 11).await;
    assert_eq!(bob.receive().await[..2], [1, 254]);
}

/// A processor that has other work makes steps this long, too.
#[tokio::test]
async fn a_long_step_does_not_end_a_game() {
    let slow = module(&game(
        "(local $left i32)
        (local.set $left (i32.const 400000000))
        (loop $again
            (br_if $again (local.tee $left (i32.sub (local.get $left) (i32.const 1)))))
        (call $send (i32.const 255) (i32.const 0) (i32.const 0) (i32.const 4))",
    ));
    let mut play = Play::start().await;
    play.open(1, Some(simulation(&slow))).await;
    let alice = play.enter(1, 10).await;

    assert_eq!(alice.receive().await[..2], [1, 254]);
}

#[rstest]
#[case::no_module("this is nothing")]
#[case::it_wants_something_else(
    &wrong_module(r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32)))"#)
)]
#[case::it_wants_too_much_memory(&wrong_module(r#"(memory (export "memory") 2000)"#))]
#[tokio::test]
async fn what_is_no_game_fails(#[case] file: &str) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("rules.wasm");
    let bytes = wat::parse_str(file).unwrap_or_else(|_| file.as_bytes().to_vec());
    std::fs::write(&path, bytes).unwrap();
    let mut play = Play::start().await;

    let simulation = Simulation {
        module: path,
        setup: json!(null),
    };
    play.open(1, Some(simulation)).await;

    assert!(matches!(
        play.news().await,
        FromPlay::Failed { arena: 1, .. }
    ));
}

fn wrong_module(inside: &str) -> String {
    format!("(module {inside})")
}
