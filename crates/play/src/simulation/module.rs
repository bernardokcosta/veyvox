//! The WebAssembly module with the rules of a game.
//!
//! It exports
//!
//! | | |
//! |---|---|
//! | `memory` | its memory |
//! | `allocate(length) -> address` | room for what the next call gets |
//! | `start(address, length)` | the setup, as JSON. Once, first |
//! | `enter(seat, address, length)` | somebody is there; their id, as text |
//! | `leave(seat)` | they are not any more |
//! | `message(seat, reliable, address, length)` | what a player says |
//! | `tick()` | one step in time |
//! | `hear(address, length)` | JSON from the part of the game in the server. May be missing |
//! | `latency(seat, microseconds)` | how long a message takes to a player and back, a few times a second. May be missing |
//!
//! and may import from `veyvox`
//!
//! | | |
//! |---|---|
//! | `send(seat, reliable, address, length)` | to a seat, or to everybody with 255 |
//! | `say(address, length)` | JSON for the part of the game in the server |
//! | `log(address, length)` | a line for the developer |
//!
//! There is nothing else: no clock, no chance, no files, no network. So the same module
//! calculates the same in a browser, which can then show a player's own steps before
//! the server confirms them.

use std::sync::Weak;

use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use tokio::sync::mpsc;
use veyvox_protocol::play::{Arena, FromPlay};
use wasmtime::{
    Caller, Engine, Extern, Instance, Linker, Memory, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

use super::Input;
use crate::{
    room::Room,
    wire::{MAX_FAST, MAX_RELIABLE, MAX_SEATS, Way},
};

/// Where the imports are.
const IMPORTS: &str = "veyvox";
/// Everybody, for `send`.
const EVERYBODY: u32 = 255;

/// How much memory a game may use.
const MEMORY: usize = 128 * 1024 * 1024;
/// How long the start may take, in steps of [`super::CLOCK`]: 5 seconds. It may build a
/// whole map.
const START: u64 = 500;
/// How long any other call may take, in the same steps: about a second. That is for a
/// game that never comes back. The clock on the wall also runs while the computer does
/// something else, so a shorter limit ends healthy matches on a busy server.
const CALL: u64 = 100;
/// The longest line in the log.
const MAX_LINE: usize = 1024;
/// The longest thing to say to the server.
const MAX_SAID: usize = 64 * 1024;

/// What a game can reach.
pub(super) struct Outside {
    pub arena: Arena,
    pub room: Weak<Room>,
    pub events: mpsc::Sender<FromPlay>,
}

struct Inside {
    outside: Outside,
    limits: StoreLimits,
}

/// A game that runs.
pub(super) struct Module {
    store: Store<Inside>,
    memory: Memory,
    allocate: TypedFunc<u32, u32>,
    enter: TypedFunc<(u32, u32, u32), ()>,
    leave: TypedFunc<u32, ()>,
    message: TypedFunc<(u32, u32, u32, u32), ()>,
    tick: TypedFunc<(), ()>,
    hear: Option<TypedFunc<(u32, u32), ()>>,
    latency: Option<TypedFunc<(u32, u32), ()>>,
}

impl Module {
    /// Starts it.
    pub(super) fn start(rules: &wasmtime::Module, setup: &Value, outside: Outside) -> Result<Self> {
        let engine = rules.engine();
        let mut store = Store::new(
            engine,
            Inside {
                outside,
                limits: StoreLimitsBuilder::new()
                    .memory_size(MEMORY)
                    .instances(1)
                    .memories(1)
                    .build(),
            },
        );
        store.limiter(|inside| &mut inside.limits);
        store.set_epoch_deadline(START);

        let instance = imports(engine)?.instantiate(&mut store, rules)?;
        let mut game = Self::find(store, &instance)?;
        let start = instance.get_typed_func::<(u32, u32), ()>(&mut game.store, "start")?;

        let setup = serde_json::to_vec(setup)?;
        let (address, length) = game.write(&setup)?;
        start.call(&mut game.store, (address, length))?;
        Ok(game)
    }

    fn find(mut store: Store<Inside>, instance: &Instance) -> Result<Self> {
        let mut optional = |name| {
            instance
                .get_func(&mut store, name)
                .map(|function| function.typed(&store))
                .transpose()
        };
        let (hear, latency) = (optional("hear")?, optional("latency")?);
        Ok(Self {
            memory: instance
                .get_memory(&mut store, "memory")
                .context("no memory")?,
            allocate: instance.get_typed_func(&mut store, "allocate")?,
            enter: instance.get_typed_func(&mut store, "enter")?,
            leave: instance.get_typed_func(&mut store, "leave")?,
            message: instance.get_typed_func(&mut store, "message")?,
            tick: instance.get_typed_func(&mut store, "tick")?,
            hear,
            latency,
            store,
        })
    }

    /// Tells the game what happened.
    pub(super) fn take(&mut self, input: &Input) -> Result<()> {
        self.store.set_epoch_deadline(CALL);
        match input {
            Input::Enter { seat, player } => {
                let (address, length) = self.write(player.to_string().as_bytes())?;
                self.enter
                    .call(&mut self.store, (u32::from(*seat), address, length))?;
            }
            Input::Leave { seat } => self.leave.call(&mut self.store, u32::from(*seat))?,
            Input::Message { seat, payload, way } => {
                let (address, length) = self.write(payload)?;
                let is_reliable = u32::from(*way == Way::Reliable);
                self.message.call(
                    &mut self.store,
                    (u32::from(*seat), is_reliable, address, length),
                )?;
            }
            Input::Latency { seat, microseconds } => {
                if let Some(latency) = &self.latency {
                    latency.call(&mut self.store, (u32::from(*seat), *microseconds))?;
                }
            }
            Input::Tell(message) => {
                if let Some(hear) = self.hear.clone() {
                    let (address, length) = self.write(message)?;
                    hear.call(&mut self.store, (address, length))?;
                }
            }
        }
        Ok(())
    }

    /// One step in time.
    pub(super) fn tick(&mut self) -> Result<()> {
        self.store.set_epoch_deadline(CALL);
        self.tick.call(&mut self.store, ())?;
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(u32, u32)> {
        let length = u32::try_from(bytes.len())?;
        let address = self.allocate.call(&mut self.store, length)?;
        self.memory
            .write(&mut self.store, usize::try_from(address)?, bytes)
            .context("allocate gave an address outside the memory")?;
        Ok((address, length))
    }
}

fn imports(engine: &Engine) -> Result<Linker<Inside>> {
    let mut linker = Linker::new(engine);
    linker
        .func_wrap(
            IMPORTS,
            "send",
            |mut caller: Caller<'_, Inside>, seat, reliable: u32, address, length| {
                send(&mut caller, seat, reliable != 0, address, length)
                    .map_err(wasmtime::Error::from_anyhow)
            },
        )?
        .func_wrap(
            IMPORTS,
            "say",
            |mut caller: Caller<'_, Inside>, address, length| {
                say(&mut caller, address, length).map_err(wasmtime::Error::from_anyhow)
            },
        )?
        .func_wrap(
            IMPORTS,
            "log",
            |mut caller: Caller<'_, Inside>, address, length| {
                log(&mut caller, address, length).map_err(wasmtime::Error::from_anyhow)
            },
        )?;
    Ok(linker)
}

fn send(
    caller: &mut Caller<'_, Inside>,
    seat: u32,
    is_reliable: bool,
    address: u32,
    length: u32,
) -> Result<()> {
    let (way, longest) = if is_reliable {
        (Way::Reliable, MAX_RELIABLE)
    } else {
        (Way::Fast, MAX_FAST)
    };
    let to = match seat {
        EVERYBODY => None,
        seat if seat < u32::from(MAX_SEATS) => Some(u8::try_from(seat)?),
        _ => bail!("there is no seat {seat}"),
    };

    let room = caller.data().outside.room.upgrade();
    let message = read(caller, address, length, longest)?;
    if let Some(room) = room {
        room.say(to, message, way);
    }
    Ok(())
}

fn say(caller: &mut Caller<'_, Inside>, address: u32, length: u32) -> Result<()> {
    let message = serde_json::from_slice(read(caller, address, length, MAX_SAID)?)
        .context("what it says is no JSON")?;
    let outside = &caller.data().outside;
    outside
        .events
        .try_send(FromPlay::Said {
            arena: outside.arena,
            message,
        })
        .context("it says too much")
}

fn log(caller: &mut Caller<'_, Inside>, address: u32, length: u32) -> Result<()> {
    let arena = caller.data().outside.arena;
    let line = String::from_utf8_lossy(read(caller, address, length, MAX_LINE)?).into_owned();
    tracing::info!(arena, "a game says: {line}");
    Ok(())
}

/// What the game has in its memory there.
fn read<'a>(
    caller: &'a mut Caller<'_, Inside>,
    address: u32,
    length: u32,
    longest: usize,
) -> Result<&'a [u8]> {
    let start = usize::try_from(address)?;
    let length = usize::try_from(length)?;
    if length > longest {
        bail!("{length} bytes, and {longest} are allowed");
    }

    let memory = caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .context("no memory")?;
    memory
        .data(caller)
        .get(start..start + length)
        .context("an address outside the memory")
}
