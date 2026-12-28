//! Games whose rules are calculated here, [`TICKS_PER_SECOND`] times a second. Each has
//! a thread of its own: one that takes long does not hold up another, and a clock does
//! not wait behind sockets.

mod module;

use std::{
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

use anyhow::Result;
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::sync::mpsc;
use veyvox_domain::ids::UserId;
use veyvox_protocol::play::{Arena, FromPlay, Simulation, TICKS_PER_SECOND};
use wasmtime::{Config, Engine};

use self::module::{Module, Outside};
use crate::{room::Room, wire::Way};

/// Time between two ticks.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Ticks that are late by more than this are left out. Otherwise a computer that stood
/// still would hurry through them, and players would see the match in fast motion.
const TOO_LATE: Duration = Duration::from_millis(100);
/// How exact the limit on the time of a call is.
const CLOCK: Duration = Duration::from_millis(10);
/// Messages of players that wait for a tick. A room full of the fastest players sends
/// that many in a sixth of a second.
const WAITING: usize = 4096;

/// What happened since the last tick, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Input {
    /// Somebody is there, for the first time or again.
    Enter { seat: u8, player: UserId },
    /// Their connection ended.
    Leave { seat: u8 },
    /// They said something.
    Message { seat: u8, payload: Bytes, way: Way },
    /// The part of the game in the server said something, as JSON.
    Tell(Bytes),
}

/// Collects what happens until the next tick.
#[derive(Debug, Clone, Default)]
pub(crate) struct Inputs(Arc<Mutex<Vec<Input>>>);

impl Inputs {
    /// Adds one. A message too many is dropped and `false` is the answer.
    pub(crate) fn push(&self, input: Input) -> bool {
        let mut inputs = self.0.lock();
        if inputs.len() >= WAITING && matches!(input, Input::Message { .. }) {
            return false;
        }
        inputs.push(input);
        true
    }

    fn take_into(&self, taken: &mut Vec<Input>) {
        std::mem::swap(&mut *self.0.lock(), taken);
    }
}

/// Starts games and stops those that take too long.
pub(crate) struct Simulations {
    engine: Engine,
    /// How many run. The clock of the engine stands still while there are none.
    running: Arc<AtomicUsize>,
    clock: Thread,
}

impl Simulations {
    pub(crate) fn new() -> Result<Self> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config)?;

        let running = Arc::new(AtomicUsize::new(0));
        let clock = thread::Builder::new().name("game clock".into()).spawn({
            let (engine, running) = (engine.clone(), running.clone());
            move || {
                loop {
                    if running.load(Ordering::Acquire) == 0 {
                        thread::park();
                    }
                    thread::sleep(CLOCK);
                    engine.increment_epoch();
                }
            }
        })?;

        Ok(Self {
            engine,
            running,
            clock: clock.thread().clone(),
        })
    }

    /// Starts one, and gives the room it is played in. Players can enter it already.
    pub(crate) fn start(
        &self,
        arena: Arena,
        simulation: Simulation,
        events: mpsc::Sender<FromPlay>,
    ) -> Arc<Room> {
        let inputs = Inputs::default();
        let room = Arc::new(Room::new(Some(inputs.clone())));

        let running = Running::new(&self.running);
        self.clock.unpark();

        let engine = self.engine.clone();
        let there = Arc::downgrade(&room);
        let outside = Outside {
            arena,
            room: there.clone(),
            events: events.clone(),
        };
        let started = thread::Builder::new().name("game".into()).spawn(move || {
            let _running = running;
            let result = Module::load(&engine, &simulation.module, &simulation.setup, outside)
                .and_then(|module| play(module, &there, &inputs));
            if let Err(error) = result {
                fail(arena, &there, &events, &simulation.module, &error);
            }
        });
        if let Err(error) = started {
            // Whoever comes finds a room in which nothing happens, and leaves.
            tracing::error!(%error, "no thread for a game");
        }
        room
    }
}

/// Counts a game for as long as it lives.
struct Running(Arc<AtomicUsize>);

impl Running {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count.clone())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Plays until the room is gone.
fn play(mut module: Module, room: &Weak<Room>, inputs: &Inputs) -> Result<()> {
    let mut taken = Vec::new();
    let mut next = Instant::now();
    loop {
        // Not held while waiting: the room ends when everybody else let go of it.
        let Some(is_played) = room.upgrade().map(|room| room.is_anybody_there()) else {
            return Ok(());
        };

        inputs.take_into(&mut taken);
        for input in taken.drain(..) {
            module.take(&input)?;
        }
        // Without players time stands still.
        if is_played {
            module.tick()?;
        }

        next += TICK;
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else if now - next > TOO_LATE {
            next = now;
        }
    }
}

fn fail(
    arena: Arena,
    room: &Weak<Room>,
    events: &mpsc::Sender<FromPlay>,
    module: &Path,
    error: &anyhow::Error,
) {
    tracing::warn!(module = %module.display(), error = format!("{error:#}"), "a game failed");
    let failed = FromPlay::Failed {
        arena,
        reason: format!("{error:#}"),
    };
    // Its own thread, so waiting is fine.
    drop(events.blocking_send(failed));
    if let Some(room) = room.upgrade() {
        room.close();
    }
}
