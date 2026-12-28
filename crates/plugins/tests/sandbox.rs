//! Games that behave well, and games that do not. They are written as text of
//! WebAssembly, so each does exactly one thing.
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a test that cannot go on has failed"
)]

use std::{
    fmt::Write as _,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_plugins::{CallError, Ending, Host, Instance, Limits, MAX_FRAME, Sandbox, Thrown};

const PAGE: usize = 64 * 1024;
const NULL: &str = r#"{"type":"return","value":null}"#;
const CALL: &str = r#"{"type":"call","method":"add","args":[1,2]}"#;

/// Notes what a game asks for.
#[derive(Default)]
struct Notes {
    calls: Mutex<Vec<(String, Vec<Value>)>>,
    lines: Mutex<Vec<String>>,
}

impl Host for Notes {
    fn call(&self, method: &str, arguments: Vec<Value>) -> Result<Value, Thrown> {
        let sum = arguments.iter().filter_map(Value::as_i64).sum::<i64>();
        self.calls
            .lock()
            .unwrap()
            .push((method.to_owned(), arguments));
        if sum > 100 {
            return Err(Thrown::new("too much"));
        }
        Ok(json!(sum))
    }

    fn print(&self, line: &str) {
        self.lines.lock().unwrap().push(line.to_owned());
    }
}

/// A module that answers `start` and then does `body` for each call. In it, `$read`
/// puts a message at `$message` and returns its length, or 0 at the end, and
/// `$say n` writes the nth of `texts`, which `$start` + 1000 n is the place of.
fn module(imports: &str, body: &str, texts: &[&str]) -> Vec<u8> {
    let mut data = String::new();
    for (index, text) in [NULL].iter().chain(texts).enumerate() {
        let length = u32::try_from(text.len()).unwrap().to_le_bytes();
        let _ = write!(data, "(data (i32.const {}) \"", 1000 + index * 1000);
        for byte in length.iter().chain(text.as_bytes()) {
            let _ = write!(data, "\\{byte:02x}");
        }
        data.push_str("\")\n");
    }

    let text = format!(
        r#"(module
          (import "wasi_snapshot_preview1" "fd_read"
            (func $fd_read (param i32 i32 i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "fd_write"
            (func $fd_write (param i32 i32 i32 i32) (result i32)))
          {imports}
          (memory (export "memory") 2)
          (global $message i32 (i32.const 65536))
          {data}
          (func $get (param $at i32) (param $size i32) (result i32)
            (i32.store (i32.const 0) (local.get $at))
            (i32.store (i32.const 4) (local.get $size))
            (drop (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))
            (i32.load (i32.const 8)))
          (func $read (result i32)
            (if (i32.eqz (call $get (global.get $message) (i32.const 4))) (then (return (i32.const 0))))
            (call $get (i32.add (global.get $message) (i32.const 4)) (i32.load (global.get $message))))
          (func $write (param $file i32) (param $at i32) (param $size i32)
            (i32.store (i32.const 0) (local.get $at))
            (i32.store (i32.const 4) (local.get $size))
            (drop (call $fd_write (local.get $file) (i32.const 0) (i32.const 1) (i32.const 8))))
          (func $send (param $at i32)
            (call $write (i32.const 1) (local.get $at) (i32.add (i32.load (local.get $at)) (i32.const 4))))
          (func $say (param $index i32)
            (call $send (i32.add (i32.const 1000) (i32.mul (local.get $index) (i32.const 1000)))))
          (func (export "_start")
            (local $count i32)
            (drop (call $read))
            (call $say (i32.const 0))
            (loop $next
              (if (i32.eqz (call $read)) (then (return)))
              {body}
              (br $next))))"#
    );
    wat::parse_str(text).unwrap()
}

fn limits() -> Limits {
    Limits {
        call: Duration::from_millis(200),
        ..Limits::with_memory(4 * PAGE)
    }
}

async fn start(module: &[u8]) -> (Result<Instance, CallError>, Arc<Notes>) {
    let sandbox = Sandbox::new().unwrap();
    let program = sandbox.compile(module, None).unwrap();
    let notes = Arc::new(Notes::default());
    let game = Instance::start(
        &sandbox,
        program,
        Arc::clone(&notes) as _,
        limits(),
        &json!({}),
    )
    .await;
    (game, notes)
}

/// What becomes of a game that does this when it is called.
async fn end(imports: &str, body: &str, texts: &[&str]) -> Ending {
    let (game, _) = start(&module(imports, body, texts)).await;
    let game = game.unwrap();
    let CallError::Ended(ending) = game.call("act", ()).await.unwrap_err() else {
        panic!("the game goes on");
    };

    assert_eq!(game.ended().await, ending);
    assert_eq!(
        game.call("act", ()).await.unwrap_err(),
        ending.clone().into()
    );
    ending
}

#[tokio::test]
async fn a_game_answers_one_call_after_the_other() {
    let answer = r#"{"type":"return","value":{"b":1,"a":[2.50]}}"#;
    let (game, _) = start(&module("", "(call $say (i32.const 1))", &[answer])).await;
    let game = game.unwrap();

    let calls = (0..100).map(|_| game.call("getState", ("room", 1)));
    for answer in futures_util::future::join_all(calls).await {
        // Not read on the way, so the order of names and numbers stay.
        assert_eq!(answer.unwrap().get(), r#"{"b":1,"a":[2.50]}"#);
    }
    assert_eq!(game.memory(), 2 * PAGE);
}

#[tokio::test]
async fn a_game_can_ask_the_server_while_it_works() {
    let body = "(call $say (i32.const 1)) (drop (call $read)) (call $send (global.get $message))";
    let (game, notes) = start(&module("", body, &[CALL])).await;

    let answer = game.unwrap().call("act", ()).await.unwrap();

    assert_eq!(answer.get(), "3");
    assert_eq!(
        notes.calls.lock().unwrap()[..],
        [("add".to_owned(), vec![json!(1), json!(2)])]
    );
}

#[tokio::test]
async fn errors_go_through_in_both_directions() {
    let refused = r#"{"type":"call","method":"add","args":[200]}"#;
    let body = "(call $say (i32.const 1)) (drop (call $read)) (call $send (global.get $message))";
    let (game, _) = start(&module("", body, &[refused])).await;
    let game = game.unwrap();

    for _ in 0..2 {
        // The game passes on what it got.
        let error = game.call("act", ()).await.unwrap_err();
        assert_eq!(error, Thrown::new("too much").into());
    }
}

#[tokio::test]
async fn a_game_ends_when_there_are_no_more_calls() {
    let (game, _) = start(&module("", "(call $say (i32.const 0))", &[])).await;
    let game = game.unwrap();
    let ended = game.ended();

    game.stop().await;

    assert_eq!(ended.await, Ending::Stopped);
    assert_eq!(
        game.call("act", ()).await.unwrap_err(),
        Ending::Stopped.into()
    );
}

#[tokio::test]
async fn a_game_that_does_not_want_to_stop_is_ended() {
    for body in [
        // Reads on and on, or does something else at the end.
        "(call $say (i32.const 0)) (loop $on (drop (call $read)) (br $on))",
        "(call $say (i32.const 0)) (drop (call $read)) (loop $on (br $on))",
    ] {
        let (game, _) = start(&module("", body, &[])).await;
        let game = game.unwrap();
        game.call("act", ()).await.unwrap();
        let ended = game.ended();
        drop(game);
        assert_eq!(ended.await, Ending::Stopped);
    }
}

#[tokio::test]
async fn a_game_that_is_dropped_ends() {
    let (game, _) = start(&module("", "(call $say (i32.const 0))", &[])).await;
    let ended = game.unwrap().ended();
    assert_eq!(ended.await, Ending::Stopped);
}

#[tokio::test]
async fn a_game_that_never_answers_is_ended() {
    let from = Instant::now();
    assert_eq!(end("", "(loop $on (br $on))", &[]).await, Ending::TooSlow);
    assert!(from.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_game_that_waits_is_not_slow() {
    let (game, _) = start(&module("", "(call $say (i32.const 0))", &[])).await;
    let game = game.unwrap();

    tokio::time::sleep(limits().call * 2).await;

    assert!(game.call("act", ()).await.is_ok());
}

#[tokio::test]
async fn a_call_can_be_given_more_time() {
    let body = "(local.set $count (i32.const 0))
        (loop $on
          (local.set $count (i32.add (local.get $count) (i32.const 1)))
          (br_if $on (i64.lt_u (call $now) (i64.add (i64.load (i32.const 24)) (i64.const 400000000)))))
        (call $say (i32.const 0))";
    let imports = r#"(import "wasi_snapshot_preview1" "clock_time_get"
        (func $clock (param i32 i64 i32) (result i32)))
        (func $now (result i64)
          (drop (call $clock (i32.const 1) (i64.const 0) (i32.const 16)))
          (if (i64.eqz (i64.load (i32.const 24)))
            (then (i64.store (i32.const 24) (i64.load (i32.const 16)))))
          (i64.load (i32.const 16)))"#;
    let (game, _) = start(&module(imports, body, &[])).await;

    let answer = game
        .unwrap()
        .call_within(Duration::from_secs(5), "act", ())
        .await;

    assert!(answer.is_ok());
}

#[tokio::test]
async fn a_game_that_takes_too_much_memory_is_ended() {
    let body = "(loop $on (drop (memory.grow (i32.const 1))) (br $on))";
    assert_eq!(end("", body, &[]).await, Ending::OutOfMemory);
}

#[tokio::test]
async fn a_game_that_crashes_says_how() {
    for (body, reason) in [
        ("(unreachable)", "unreachable"),
        (
            "(drop (i32.load (i32.const -8)))",
            "out of bounds memory access",
        ),
        (
            "(drop (i32.div_u (i32.const 1) (i32.const 0)))",
            "divide by zero",
        ),
    ] {
        let ending = end("", body, &[]).await;
        assert!(
            matches!(&ending, Ending::Crashed(text) if text.contains(reason)),
            "{ending:?}"
        );
    }
}

#[tokio::test]
async fn a_game_can_end_itself() {
    let exit = r#"(import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))"#;
    assert_eq!(
        end(exit, "(call $exit (i32.const 3))", &[]).await,
        Ending::Exited(3)
    );
}

#[rstest]
#[case::no_json("(call $say (i32.const 1))", "{")]
#[case::an_unknown_kind("(call $say (i32.const 1))", r#"{"type":"wish"}"#)]
#[case::two_answers(
    "(call $say (i32.const 0)) (call $say (i32.const 0)) (drop (call $read))",
    ""
)]
#[case::half_a_message(
    "(call $write (i32.const 1) (i32.const 1000) (i32.const 9)) (drop (call $read))",
    ""
)]
#[case::no_answer("(drop (call $read)) (drop (call $read))", "")]
#[case::a_question_after_a_question("(call $say (i32.const 1)) (call $say (i32.const 1))", CALL)]
#[case::too_long(
    "(i32.store (i32.const 500) (i32.const 4194305)) (call $write (i32.const 1) (i32.const 500) (i32.const 4))",
    ""
)]
#[tokio::test]
async fn a_game_that_does_not_keep_to_the_messages_is_ended(
    #[case] body: &str,
    #[case] text: &str,
) {
    let (game, _) = start(&module("", body, &[text])).await;
    let game = game.unwrap();

    let _ = game.call("act", ()).await;

    let ending = game.ended().await;
    assert!(matches!(ending, Ending::BadMessage(_)), "{ending:?}");
}

#[tokio::test]
async fn a_call_that_is_too_long_does_not_get_to_the_game() {
    let (game, _) = start(&module("", "(call $say (i32.const 0))", &[])).await;
    let game = game.unwrap();

    let refused = game.call("act", ["x".repeat(MAX_FRAME)]).await;

    assert!(matches!(refused, Err(CallError::Thrown(_))));
    assert!(game.call("act", ()).await.is_ok());
}

#[tokio::test]
async fn a_game_has_no_files_network_or_environment() {
    let imports = r#"
        (import "wasi_snapshot_preview1" "path_open"
          (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
        (import "wasi_snapshot_preview1" "sock_accept"
          (func $accept (param i32 i32 i32) (result i32)))
        (import "wasi_snapshot_preview1" "fd_prestat_get" (func $directory (param i32 i32) (result i32)))
        (import "wasi_snapshot_preview1" "environ_sizes_get" (func $environment (param i32 i32) (result i32)))
        (func $expect (param i32 i32) (if (i32.ne (local.get 0) (local.get 1)) (then (unreachable))))"#;
    let body = "
        (i32.store (i32.const 16) (i32.const 9))
        (call $expect (call $environment (i32.const 16) (i32.const 20)) (i32.const 0))
        (call $expect (i32.load (i32.const 16)) (i32.const 0))
        (call $expect (call $directory (i32.const 3) (i32.const 16)) (i32.const 8))
        (call $expect (call $accept (i32.const 3) (i32.const 0) (i32.const 16)) (i32.const 52))
        (call $expect (call $open (i32.const 3) (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 0)
          (i64.const 0) (i64.const 0) (i32.const 0) (i32.const 16)) (i32.const 52))
        (call $expect (call $fd_write (i32.const 3) (i32.const 0) (i32.const 1) (i32.const 8)) (i32.const 8))
        (call $say (i32.const 0))";
    let (game, _) = start(&module(imports, body, &[])).await;

    assert!(game.unwrap().call("act", ()).await.is_ok());
}

#[tokio::test]
async fn an_address_outside_the_memory_is_refused_to_the_game() {
    let imports = r#"
        (import "wasi_snapshot_preview1" "random_get" (func $random (param i32 i32) (result i32)))
        (func $expect (param i32) (if (i32.ne (local.get 0) (i32.const 21)) (then (unreachable))))"#;
    let body = "
        (call $expect (call $random (i32.const 131070) (i32.const 8)))
        (call $expect (call $random (i32.const -1) (i32.const -1)))
        (call $expect (call $fd_write (i32.const 1) (i32.const 131070) (i32.const 1) (i32.const 8)))
        (call $expect (call $fd_write (i32.const 1) (i32.const 0) (i32.const -1) (i32.const 8)))
        (call $say (i32.const 0))";
    let (game, _) = start(&module(imports, body, &[])).await;

    assert!(game.unwrap().call("act", ()).await.is_ok());
}

#[tokio::test]
async fn what_a_game_prints_is_kept_but_not_endlessly() {
    let line = "(call $write (i32.const 2) (i32.const 1004) (i32.const 6))
        (i32.store8 (i32.const 500) (i32.const 10))
        (call $write (i32.const 2) (i32.const 500) (i32.const 1))";
    let body = format!(
        "(local.set $count (i32.const 100))
         (loop $on {line}
           (local.set $count (i32.sub (local.get $count) (i32.const 1)))
           (br_if $on (local.get $count)))
         (call $write (i32.const 2) (i32.const 1004) (i32.const 1500))
         (call $say (i32.const 0))"
    );
    let (game, notes) = start(&module("", &body, &[])).await;
    game.unwrap().call("act", ()).await.unwrap();

    let lines = notes.lines.lock().unwrap();
    assert_eq!(lines.len(), 20);
    assert!(lines.iter().all(|line| line == &NULL[..6]), "{lines:?}");
}

#[rstest]
#[case::another_import(r#"(module (import "env" "fetch" (func)) (memory (export "memory") 1) (func (export "_start")))"#)]
#[case::no_program(r#"(module (memory (export "memory") 1))"#)]
#[case::too_much_memory(r#"(module (memory (export "memory") 100) (func (export "_start")))"#)]
#[case::ends_at_once(r#"(module (memory (export "memory") 1) (func (export "_start")))"#)]
#[tokio::test]
async fn a_module_that_cannot_run_does_not_start(#[case] module: &str) {
    let (game, _) = start(&wat::parse_str(module).unwrap()).await;
    assert!(matches!(game, Err(CallError::Ended(_))), "{game:?}");
}

#[test]
fn what_is_no_module_is_refused() {
    let sandbox = Sandbox::new().unwrap();
    assert!(sandbox.compile(b"console.log(1)", None).is_err());
}

#[test]
fn a_module_that_was_compiled_is_kept_and_a_damaged_file_is_replaced() {
    let directory = tempfile::tempdir().unwrap();
    let bytes = module("", "(call $say (i32.const 0))", &[]);
    let file = || {
        let mut files = std::fs::read_dir(directory.path()).unwrap();
        files.next().unwrap().unwrap().path()
    };

    Sandbox::new()
        .unwrap()
        .compile(&bytes, Some(directory.path()))
        .unwrap();
    let whole = std::fs::read(file()).unwrap();
    std::fs::write(file(), b"broken").unwrap();
    Sandbox::new()
        .unwrap()
        .compile(&bytes, Some(directory.path()))
        .unwrap();

    assert_eq!(std::fs::read(file()).unwrap().len(), whole.len());
}

#[tokio::test]
async fn a_call_without_arguments_has_an_empty_list_of_them() {
    let body = "(call $write (i32.const 2)
           (i32.add (global.get $message) (i32.const 4)) (i32.load (global.get $message)))
         (call $say (i32.const 0))";
    let (game, notes) = start(&module("", body, &[])).await;
    let game = game.unwrap();

    game.call("tick", ()).await.unwrap();
    game.call("tick", (1, "two")).await.unwrap();
    game.stop().await;

    let lines = notes.lines.lock().unwrap().concat();
    assert!(
        lines.starts_with(concat!(
            r#"{"type":"call","method":"tick","args":[]}"#,
            r#"{"type":"call","method":"tick","args":[1,"two"]}"#
        )),
        "{lines}"
    );
}
