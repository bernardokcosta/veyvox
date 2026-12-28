//! Ends games that take too long.
//!
//! The code of a game looks at a counter now and then, and whenever that went on, it
//! has to say how long it works already. Here is who counts. Nothing runs while no
//! game does.

use std::{
    sync::{Arc, Weak},
    thread,
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use wasmtime::Engine;

/// How exactly time is measured.
const TICK: Duration = Duration::from_millis(25);

/// Counts while games work.
pub(crate) struct Clock {
    working: Mutex<usize>,
    changed: Condvar,
}

/// One game works. It stops counting for it when this is dropped.
pub(crate) struct Working(Arc<Clock>);

impl Clock {
    /// Starts the thread that counts. It ends with the clock.
    pub(crate) fn start(engine: Engine) -> std::io::Result<Arc<Self>> {
        let clock = Arc::new(Self {
            working: Mutex::new(0),
            changed: Condvar::new(),
        });
        let weak = Arc::downgrade(&clock);
        thread::Builder::new()
            .name("game-clock".to_owned())
            .spawn(move || count(&weak, &engine))?;
        Ok(clock)
    }

    pub(crate) fn work(self: &Arc<Self>) -> Working {
        let mut working = self.working.lock();
        *working += 1;
        self.changed.notify_one();
        Working(Arc::clone(self))
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        *self.0.working.lock() -= 1;
    }
}

/// Waits without holding on to the clock for long, so that it can end.
const IDLE: Duration = Duration::from_secs(5);

fn count(clock: &Weak<Clock>, engine: &Engine) {
    while let Some(clock) = clock.upgrade() {
        let mut working = clock.working.lock();
        if *working == 0 {
            clock.changed.wait_for(&mut working, IDLE);
            continue;
        }
        drop(working);
        drop(clock);

        thread::sleep(TICK);
        engine.increment_epoch();
    }
}
