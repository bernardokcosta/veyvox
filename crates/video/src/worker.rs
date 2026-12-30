//! The thread of a capture, and what wakes it.

use std::{
    fmt,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::Instant,
};

use parking_lot::{Condvar, Mutex};

use crate::{Plan, Problem};

/// Why a thread woke up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// There is a new picture.
    Picture,
    /// It should be of another size, or at another rate.
    Plan(Plan),
    /// What it captures is gone.
    Closed,
    /// It has waited long enough.
    Time,
    /// It should end.
    Stop,
}

#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "each can be on its own")]
struct State {
    has_picture: bool,
    plan: Plan,
    /// The plan was changed since the thread looked.
    is_changed: bool,
    is_closed: bool,
    is_stopping: bool,
}

/// What a capture and whoever wants it tell its thread.
#[derive(Debug)]
pub(crate) struct Work {
    state: Mutex<State>,
    changed: Condvar,
}

impl Work {
    fn new(plan: Plan) -> Self {
        Self {
            state: Mutex::new(State {
                has_picture: false,
                plan,
                is_changed: false,
                is_closed: false,
                is_stopping: false,
            }),
            changed: Condvar::new(),
        }
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock());
        self.changed.notify_one();
    }

    /// There is a new picture to take.
    pub(crate) fn has_picture(&self) {
        self.change(|state| state.has_picture = true);
    }

    /// What is captured is gone.
    pub(crate) fn has_closed(&self) {
        self.change(|state| state.is_closed = true);
    }

    pub(crate) fn is_stopping(&self) -> bool {
        self.state.lock().is_stopping
    }

    /// Waits until there is something to do, but not longer than this.
    pub(crate) fn wait(&self, until: Instant) -> Wake {
        let mut state = self.state.lock();
        loop {
            if state.is_stopping {
                return Wake::Stop;
            }
            if state.is_closed {
                return Wake::Closed;
            }
            if std::mem::take(&mut state.is_changed) {
                return Wake::Plan(state.plan);
            }
            if std::mem::take(&mut state.has_picture) {
                return Wake::Picture;
            }
            if self.changed.wait_until(&mut state, until).timed_out() {
                return Wake::Time;
            }
        }
    }
}

/// A running capture. It is over when this is dropped.
pub(crate) struct Worker {
    work: Arc<Work>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for Worker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Worker").field(&self.work).finish()
    }
}

impl Worker {
    /// Runs something on a thread of its own and waits until it says that it is open. If it
    /// ends by itself after that, `ended` learns why.
    ///
    /// # Errors
    ///
    /// If it ends before it was open.
    pub(crate) fn open(
        name: &str,
        plan: Plan,
        ended: impl FnOnce(Problem) + Send + 'static,
        run: impl FnOnce(&Arc<Work>, &mut dyn FnMut()) -> Result<(), Problem> + Send + 'static,
    ) -> Result<Self, Problem> {
        let work = Arc::new(Work::new(plan));
        let of_thread = Arc::clone(&work);
        let (tell, told) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut is_open = false;
                let result = run(&of_thread, &mut || {
                    if !std::mem::replace(&mut is_open, true) {
                        // Whoever opened it waits for this.
                        let _ = tell.send(Ok(()));
                    }
                });
                match result {
                    Err(problem) if is_open && !of_thread.is_stopping() => ended(problem),
                    Ok(()) if is_open => {}
                    result => {
                        let _ = tell.send(result.and(Err(Problem::Failed)));
                    }
                }
            })
            .map_err(|error| {
                tracing::error!(%error, "no thread for a capture");
                Problem::Failed
            })?;
        let worker = Self {
            work,
            thread: Some(thread),
        };
        told.recv().unwrap_or(Err(Problem::Failed))?;
        Ok(worker)
    }

    pub(crate) fn set(&self, plan: Plan) {
        self.work.change(|state| {
            state.is_changed |= state.plan != plan;
            state.plan = plan;
        });
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.work.change(|state| state.is_stopping = true);
        let Some(thread) = self.thread.take() else {
            return;
        };
        // Whoever drops it from its own thread cannot wait for it, but it ends by itself.
        if thread.thread().id() != thread::current().id() && thread.join().is_err() {
            tracing::error!("the thread of a capture failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use super::*;

    const PLAN: Plan = Plan {
        most: None,
        rate: 30,
    };
    const LONG: Duration = Duration::from_secs(5);

    fn soon() -> Instant {
        Instant::now() + LONG
    }

    #[test]
    fn what_cannot_be_opened_says_why() {
        let (tell, told) = channel();
        let worker = Worker::open(
            "test",
            PLAN,
            move |problem| tell.send(problem).unwrap(),
            |_, _| Err(Problem::Denied),
        );

        assert_eq!(worker.err(), Some(Problem::Denied));
        assert!(told.recv().is_err());
    }

    #[test]
    fn what_ends_by_itself_says_why() {
        let (tell, told) = channel();
        let _worker = Worker::open(
            "test",
            PLAN,
            move |problem| tell.send(problem).unwrap(),
            |_, opened| {
                opened();
                Err(Problem::Missing)
            },
        )
        .unwrap();

        assert_eq!(told.recv_timeout(LONG), Ok(Problem::Missing));
    }

    #[test]
    fn a_thread_hears_of_another_plan_once_and_ends_when_nobody_wants_it() {
        let (tell, told) = channel();
        let (say, said) = channel();
        let worker = Worker::open(
            "test",
            PLAN,
            move |problem| say.send(problem).unwrap(),
            move |work, opened| {
                opened();
                loop {
                    let wake = work.wait(soon());
                    tell.send(wake).unwrap();
                    if wake == Wake::Stop {
                        return Err(Problem::Missing);
                    }
                }
            },
        )
        .unwrap();
        let other = Plan { rate: 60, ..PLAN };
        worker.set(PLAN);
        worker.set(other);
        assert_eq!(told.recv_timeout(LONG), Ok(Wake::Plan(other)));

        drop(worker);
        assert_eq!(told.recv_timeout(LONG), Ok(Wake::Stop));
        assert!(said.recv().is_err());
    }

    #[test]
    fn waiting_ends_with_time() {
        let work = Work::new(PLAN);
        work.has_picture();

        assert_eq!(work.wait(soon()), Wake::Picture);
        assert_eq!(work.wait(Instant::now()), Wake::Time);
    }
}
