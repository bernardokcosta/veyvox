//! How fast games written in JavaScript are in the sandbox.
//!
//! `cargo run -p veyvox-plugins --example measure -- <engine.wasm> <server.mjs> [bots]`
//!
//! Plays one game with bots to its end. The game believes that time passes a hundred
//! times faster, so that nobody has to wait for bots that think. Works with games
//! that have the commands `addBot` and `start` with a revision, like Juno and Jolf.

use std::{
    env, fs,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use veyvox_plugins::{Host, Instance, Limits, RawValue, Sandbox, Thrown};

const FAST_TIME: &str = "{ const real = Date.now, from = real(); \
     Date.now = () => from + (real() - from) * 100; }\n";
const ID: &str = "measured";
const TICK: Duration = Duration::from_millis(10);

struct Quiet;

impl Host for Quiet {
    fn call(&self, method: &str, arguments: Vec<Value>) -> Result<Value, Thrown> {
        Ok(match method {
            "getChannelSpaceId" => json!("1"),
            "isUserInVoice" => json!(true),
            "getProfiles" => json!({}),
            "progression.settleRound" => json!({
                "roundId": arguments[0]["roundId"], "status": "credited",
                "participants": arguments[0]["participants"],
            }),
            _ => {
                if method.starts_with("log.") {
                    println!("  {method}: {arguments:?}");
                }
                Value::Null
            }
        })
    }

    fn print(&self, line: &str) {
        println!("  {line}");
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = env::args().skip(1);
    let engine = fs::read(arguments.next().ok_or("where is the engine?")?)?;
    let script = arguments.next().ok_or("where is the script?")?;
    let script = FAST_TIME.to_owned() + &fs::read_to_string(script)?;
    let bots: usize = arguments.next().map_or(Ok(3), |bots| bots.parse())?;
    let cache = env::temp_dir().join("veyvox-measure");
    let _ = fs::remove_dir_all(&cache);

    let sandbox = Sandbox::new()?;
    timed("compiling", || sandbox.compile(&engine, Some(&cache)))?;
    let sandbox = Sandbox::new()?;
    let program = timed("compiling again", || sandbox.compile(&engine, Some(&cache)))?;

    for _ in 0..3 {
        let from = Instant::now();
        let game = start(&sandbox, &program, &script).await?;
        println!("start: {:?}, {} MiB", from.elapsed(), game.memory() >> 20);
        game.stop().await;
    }

    let game = start(&sandbox, &program, &script).await?;
    play(&game, bots).await?;
    println!("memory at the end: {} MiB", game.memory() >> 20);
    Ok(())
}

async fn start(
    sandbox: &Sandbox,
    program: &veyvox_plugins::Program,
    script: &str,
) -> Result<Instance, veyvox_plugins::CallError> {
    Instance::start(
        sandbox,
        program.with_script(script),
        Arc::new(Quiet),
        Limits::with_memory(128 << 20),
        &json!({ "gameId": ID, "version": "1.0.0" }),
    )
    .await
}

async fn play(game: &Instance, bots: usize) -> Result<(), Box<dyn std::error::Error>> {
    let query = json!({});
    let mut calls = Vec::new();
    let mut call =
        async |method: &str, arguments: Value| -> Result<Value, Box<dyn std::error::Error>> {
            let from = Instant::now();
            let answer = game.call(method, &arguments).await;
            calls.push((method.to_owned(), from.elapsed()));
            Ok(read(&answer?)?)
        };

    let created = call("createRoom", json!(["10", "1", {}, query])).await?;
    let room = created["roomId"].as_str().ok_or("no room")?.to_owned();
    let mut state = call("getState", json!([room, "10", "1", query])).await?;
    println!(
        "a room looks like this: {}",
        state.to_string().chars().take(200).collect::<String>()
    );
    let kinds = std::iter::repeat_n("addBot", bots).chain(["start"]);
    for kind in kinds {
        let command =
            json!({ "type": kind, "gameId": id_of(&state), "revision": state["revision"] });
        state = call("handleCommand", json!([room, "10", "1", command, query])).await?;
    }

    let from = Instant::now();
    while inner(&state)["phase"] != "finished" && from.elapsed() < Duration::from_mins(3) {
        call("tick", json!([])).await?;
        call("listRooms", json!(["10"])).await?;
        state = call("getState", json!([room, "10", "1", query])).await?;
        tokio::time::sleep(TICK).await;
    }
    println!(
        "the game is {} after {:?}, revision {}",
        inner(&state)["phase"],
        from.elapsed(),
        state["revision"]
    );
    println!("a state has {} bytes", state.to_string().len());

    let mut methods: Vec<_> = calls.iter().map(|(method, _)| method.clone()).collect();
    methods.sort();
    methods.dedup();
    for method in methods {
        let mut times: Vec<_> = calls
            .iter()
            .filter(|(name, _)| *name == method)
            .map(|(_, time)| *time)
            .collect();
        times.sort();
        let at = |share: usize| times[(times.len() * share / 100).min(times.len() - 1)];
        println!(
            "{method}: {} calls, p50 {:?}, p99 {:?}, worst {:?}",
            times.len(),
            at(50),
            at(99),
            at(100)
        );
    }
    Ok(())
}

/// Juno wraps its state, Jolf does not.
fn inner(state: &Value) -> &Value {
    state.get("game").unwrap_or(state)
}

fn id_of(state: &Value) -> Value {
    inner(state).get("id").cloned().unwrap_or(json!(ID))
}

fn read(answer: &RawValue) -> serde_json::Result<Value> {
    serde_json::from_str(answer.get())
}

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let from = Instant::now();
    let done = work();
    println!("{what}: {:?}", from.elapsed());
    done
}
