//! Scripts of games, and what the engine answers for them. Here it runs without the
//! sandbox: all messages to it are written in advance.
#![expect(clippy::unwrap_used, reason = "a test that cannot go on has failed")]

use std::{
    io::{self, Cursor, Write},
    sync::{Arc, Mutex},
    thread,
};

use serde_json::{Value, json};

/// The engine calls deeply, more so without optimizations.
const STACK: usize = 64 * 1024 * 1024;

/// A game with one method that does something. The others are there because a game
/// has to have them.
fn game(before: &str, get_state: &str) -> String {
    format!(
        "{before}
         export function createGamePlugin(host) {{
           return {{
             createRoom() {{ return {{ roomId: 'a' }}; }}, handleCommand() {{}}, listRooms() {{ return []; }},
             tick() {{}}, dispose() {{}},
             getState(...args) {{ {get_state} }},
           }};
         }}"
    )
}

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[expect(clippy::needless_pass_by_value, reason = "json! makes values")]
fn call(method: &str, arguments: Value) -> Value {
    json!({ "type": "call", "method": method, "args": arguments })
}

/// What the engine writes if it gets the script and these messages.
fn answers(script: String, messages: &[Value]) -> Vec<Value> {
    let messages = [call(
        "start",
        json!([{ "gameId": "dice", "version": "1.2.3" }]),
    )]
    .iter()
    .chain(messages)
    .map(Value::to_string)
    .collect::<Vec<_>>();
    let output = Output::default();
    let written = output.clone();

    let run = move || {
        let mut input = Vec::new();
        for message in [script].iter().chain(&messages) {
            input.extend(u32::try_from(message.len()).unwrap().to_le_bytes());
            input.extend(message.as_bytes());
        }
        veyvox_game_js::run(Cursor::new(input), output).unwrap();
    };
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();

    let written = written.0.lock().unwrap();
    let mut rest = &written[..];
    let mut answers = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let (message, after) = after.split_at(u32::from_le_bytes(*length) as usize);
        answers.push(serde_json::from_slice(message).unwrap());
        rest = after;
    }
    answers
}

/// What `getState(…)` returns for a game that does this in it.
fn state(get_state: &str, arguments: Value) -> Value {
    let mut answers = answers(game("", get_state), &[call("getState", arguments)]);
    assert_eq!(answers[0], json!({ "type": "return", "value": null }));
    answers.remove(1)
}

#[test]
fn a_game_answers_calls() {
    let answer = state(
        "return { args, big: 2 ** 40 };",
        json!(["room", { "seat": 1 }]),
    );
    let expected = json!({ "args": ["room", { "seat": 1 }], "big": 1_099_511_627_776_i64 });
    assert_eq!(answer, json!({ "type": "return", "value": expected }));
}

#[test]
fn a_game_keeps_what_it_knows_between_calls() {
    let script = game("let count = 0;", "count += 1; return count;");
    let calls = [call("getState", json!([])), call("getState", json!([]))];
    assert_eq!(answers(script, &calls)[2]["value"], 2);
}

#[test]
fn a_game_can_answer_with_a_promise() {
    let answer = state(
        "return Promise.resolve(1).then((one) => one + 1);",
        json!([]),
    );
    assert_eq!(answer["value"], 2);

    let answer = state("return Promise.reject(new RangeError('late'));", json!([]));
    assert_eq!(
        answer,
        json!({ "type": "throw", "name": "RangeError", "message": "late" })
    );

    let answer = state("return new Promise(() => {});", json!([]));
    assert_eq!(answer["type"], "throw");
}

#[test]
fn what_a_game_throws_is_an_answer_and_the_game_goes_on() {
    let script = game(
        "",
        "if (args[0]) { throw new Error('juno_full'); } return 'fine';",
    );
    let calls = [
        call("getState", json!([true])),
        call("getState", json!([false])),
    ];

    let answers = answers(script, &calls);

    assert_eq!(
        answers[1],
        json!({ "type": "throw", "name": "Error", "message": "juno_full" })
    );
    assert_eq!(answers[2]["value"], "fine");
}

#[test]
fn a_game_asks_the_server_and_waits_for_the_answer() {
    let script = game(
        "",
        "try { host.isUserInVoice('1', '2'); } catch (error) { return [error.name, error.message]; }
         const settled = host.progression.settleRound({ roundId: 'r' });
         host.log.info('done', { settled });
         return settled;",
    );
    let messages = [
        call("getState", json!([])),
        json!({ "type": "return", "value": true }),
        json!({ "type": "return", "value": { "status": "credited" } }),
        json!({ "type": "return", "value": null }),
        call("getState", json!([])),
        json!({ "type": "throw", "name": "TypeError", "message": "no" }),
    ];

    let answers = answers(script, &messages);

    let written = [
        call("isUserInVoice", json!(["1", "2"])),
        call("progression.settleRound", json!([{ "roundId": "r" }])),
        call(
            "log.info",
            json!(["done", { "settled": { "status": "credited" } }]),
        ),
        json!({ "type": "return", "value": { "status": "credited" } }),
        call("isUserInVoice", json!(["1", "2"])),
        json!({ "type": "return", "value": ["TypeError", "no"] }),
    ];
    assert_eq!(answers[1..], written);
}

#[test]
fn a_game_knows_who_it_is_and_finds_what_it_needs() {
    let answer = state(
        "const bytes = crypto.getRandomValues(new Uint8Array(33));
         console.log('looks', { good: true });
         return {
           who: host.gameId + '@' + host.version,
           uuid: /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(crypto.randomUUID()),
           random: new Set(bytes).size > 10 && bytes.length === 33,
           clone: [...new Map([[1, 2]])].flat(),
           now: Date.now() > 1.6e12,
         };",
        json!([]),
    );
    let expected = json!({
        "who": "dice@1.2.3", "uuid": true, "random": true, "clone": [1, 2], "now": true,
    });
    assert_eq!(answer["value"], expected);
}

#[test]
fn a_game_finds_no_way_out() {
    let answer = state(
        "return ['process', 'require', 'fetch', 'WebSocket', 'Deno'].filter((name) => name in globalThis);",
        json!([]),
    );
    assert_eq!(answer["value"], json!([]));
}

#[test]
fn a_game_that_calls_itself_endlessly_gets_an_error() {
    let script = game(
        "const again = () => 1 + again();",
        "return args[0] ? again() : 'fine';",
    );
    let calls = [
        call("getState", json!([true])),
        call("getState", json!([false])),
    ];

    let answers = answers(script, &calls);

    assert!(
        answers[1]["message"]
            .as_str()
            .unwrap()
            .contains("recursive"),
        "{answers:?}"
    );
    assert_eq!(answers[2]["value"], "fine");
}

#[test]
fn an_answer_that_is_too_long_is_an_error() {
    let answer = state("return 'x'.repeat(5 * 1024 * 1024);", json!([]));
    assert_eq!(answer["message"], "the answer is too long");
}

#[test]
fn a_method_games_do_not_have_is_an_error() {
    let calls = [
        call("constructor", json!([])),
        call("hasActiveRooms", json!([])),
    ];
    let answers = answers(game("", ""), &calls);

    assert_eq!(answers[1]["type"], "throw");
    // It may be missing, and then nobody knows.
    assert_eq!(answers[2], json!({ "type": "return", "value": null }));
}

#[test]
fn a_script_that_is_no_game_says_so_at_the_start() {
    for (script, message) in [
        ("export const x = 1;", "must export createGamePlugin"),
        (
            "export const createGamePlugin = () => ({});",
            "returned no game",
        ),
        ("this is no script", "expected"),
        ("throw new Error('not \"today\"');", "not \"today\""),
        ("import 'node:fs';", "node:fs"),
    ] {
        let answer = answers(script.to_owned(), &[]).remove(0);
        assert_eq!(answer["type"], "throw", "{script}");
        assert!(
            answer["message"].as_str().unwrap().contains(message),
            "{answer}"
        );
    }
}
