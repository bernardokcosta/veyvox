//! One game that runs.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use serde::Serialize;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};
use wasmtime::{Store, Trap, UpdateDeadline};

use crate::{
    Host, Program, Sandbox, Thrown,
    guest::{Ending, Guest, Request, encode},
    message::{ToGame, frame},
    sandbox::MAX_STACK,
    wasi,
};

/// Calls that wait for a game which is busy. Further ones wait before they get here.
const QUEUE: usize = 32;
/// What a thread needs besides the stack of the game.
const OWN_STACK: usize = 1024 * 1024;
/// The function programs start with.
const ENTRY: &str = "_start";

/// How much a game may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Its memory, in bytes.
    pub memory: usize,
    /// How long it may take until it can be called.
    pub start: Duration,
    /// How long it may work on a call.
    pub call: Duration,
    /// How long it may tidy up.
    pub stop: Duration,
}

impl Limits {
    /// The usual times, with this much memory.
    #[must_use]
    pub const fn with_memory(bytes: usize) -> Self {
        Self {
            memory: bytes,
            start: Duration::from_secs(20),
            call: Duration::from_secs(5),
            stop: Duration::from_secs(1),
        }
    }
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// The game says no. It goes on.
    #[error(transparent)]
    Thrown(#[from] Thrown),
    /// The game does not run any more.
    #[error(transparent)]
    Ended(#[from] Ending),
}

/// A game that runs, on a thread of its own. It is stopped when this is dropped.
#[derive(Debug)]
pub struct Instance {
    requests: mpsc::Sender<Request>,
    ending: watch::Receiver<Option<Ending>>,
    limits: Limits,
    memory: Arc<AtomicUsize>,
}

impl Instance {
    /// Starts a program. `about` is what the game gets with its first call, `start`.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be called: the module wants something that is not allowed,
    /// it ended at once, or it did not like the call.
    pub async fn start(
        sandbox: &Sandbox,
        program: Program,
        host: Arc<dyn Host>,
        limits: Limits,
        about: &impl Serialize,
    ) -> Result<Self, CallError> {
        let (requests, waiting) = mpsc::channel(QUEUE);
        let (ended, ending) = watch::channel(None);
        let input = program
            .script
            .as_deref()
            .map_or_else(|| Ok(Vec::new()), |script| frame(script.as_bytes()))
            .map_err(|error| Ending::BadMessage(error.to_string()))?;
        let memory = Arc::default();
        let guest = Guest::new(
            host,
            waiting,
            input,
            limits,
            Arc::clone(&memory),
            Arc::clone(&sandbox.clock),
        );
        let engine = sandbox.engine.clone();

        thread::Builder::new()
            .name("game".to_owned())
            .stack_size(MAX_STACK + OWN_STACK)
            .spawn(move || {
                let store = Store::new(&engine, guest);
                ended.send_replace(Some(run(store, &program)));
            })
            .map_err(|error: io::Error| Ending::Crashed(error.to_string()))?;

        let instance = Self {
            requests,
            ending,
            limits,
            memory,
        };
        instance
            .call_within(limits.start, "start", (about,))
            .await?;
        Ok(instance)
    }

    /// Calls the game and waits for its answer.
    ///
    /// # Errors
    ///
    /// Fails if the game throws, or if it is not there any more.
    pub async fn call(
        &self,
        method: &str,
        arguments: impl Serialize,
    ) -> Result<Box<RawValue>, CallError> {
        self.call_within(self.limits.call, method, arguments).await
    }

    /// Asks the game to tidy up, and ends it. Calls that are still waiting then have no
    /// answer.
    pub async fn stop(&self) {
        // It ends either way.
        let _ = self.call_within(self.limits.stop, "dispose", ()).await;
        let _ = self.requests.send(Request::Stop).await;
        self.ended().await;
    }

    /// How much memory the game took, in bytes. It never gives any back.
    #[must_use]
    pub fn memory(&self) -> usize {
        self.memory.load(Ordering::Relaxed)
    }

    /// Waits until the game ended, and says why.
    pub fn ended(&self) -> impl Future<Output = Ending> + Send + 'static {
        let mut ending = self.ending.clone();
        async move {
            ending
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|ending| ending.clone())
                .unwrap_or(Ending::Stopped)
        }
    }

    /// Like [`call`](Self::call), but the game may take up to `limit` of time.
    ///
    /// # Errors
    ///
    /// Fails if the game throws, or if it is not there any more.
    pub async fn call_within(
        &self,
        limit: Duration,
        method: &str,
        arguments: impl Serialize,
    ) -> Result<Box<RawValue>, CallError> {
        let message = encode(&ToGame::Call {
            method,
            args: arguments,
        })
        .map_err(Thrown::new)?;
        let (answer, answered) = oneshot::channel();
        let request = Request::Call {
            message,
            limit,
            answer,
        };

        if self.requests.send(request).await.is_ok()
            && let Ok(answer) = answered.await
        {
            return answer.map_err(CallError::Thrown);
        }
        Err(CallError::Ended(self.ended().await))
    }
}

/// Runs a program until it ends.
fn run(mut store: Store<Guest>, program: &Program) -> Ending {
    store.limiter(|guest| guest);
    // The game looks at every tick whether it has time left. A deadline further away
    // would not do: a function that runs since then does not notice an earlier one.
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(|store| {
        store.data().check_time()?;
        Ok(UpdateDeadline::Continue(1))
    });

    let ended = wasi::link(&mut store, &program.module)
        .and_then(|linker| linker.instantiate(&mut store, &program.module))
        .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, ENTRY))
        .and_then(|entry| entry.call(&mut store, ()));
    match ended {
        _ if store.data().is_over() => Ending::Stopped,
        Ok(()) => Ending::Exited(0),
        Err(error) => ending_of(&error),
    }
}

fn ending_of(error: &wasmtime::Error) -> Ending {
    if let Some(ending) = error.downcast_ref::<Ending>() {
        return ending.clone();
    }
    match error.downcast_ref::<Trap>() {
        Some(trap) => Ending::Crashed(trap.to_string()),
        None => Ending::Crashed(format!("{error:#}")),
    }
}
