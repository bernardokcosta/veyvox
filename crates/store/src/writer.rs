//! The one thread that changes the database.
//!
//! What waits when it gets to work shares a transaction, so a busy moment costs
//! one commit instead of many. Each change still stands alone: one that fails is
//! undone without touching the others.

use std::{
    any::Any,
    ops::Deref,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    thread,
};

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use crate::{Result, StoreError, stats::Count};

/// Changes that wait before callers have to.
const QUEUE: usize = 1024;
/// Changes in one transaction, so that a long queue does not hold back the first.
const BATCH: usize = 128;

type AfterCommit = Box<dyn FnOnce() + Send>;
type Reply = Box<dyn FnOnce(Result<()>) + Send>;

/// A change being made. Dereferences to the connection, inside its transaction.
pub struct Write<'a> {
    connection: &'a Connection,
    after_commit: Vec<AfterCommit>,
}

impl Write<'_> {
    /// Runs `action` once the change is stored, and not at all if it is undone.
    ///
    /// Actions run in the order of the changes, on the thread that writes: whoever
    /// is told about changes hears of them in the order they happened. They have to
    /// be quick, because the next change waits for them.
    pub fn after_commit(&mut self, action: impl FnOnce() + Send + 'static) {
        self.after_commit.push(Box::new(action));
    }
}

impl Deref for Write<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection
    }
}

/// A change that was made but not stored yet.
struct Made {
    after_commit: Vec<AfterCommit>,
    reply: Reply,
}

type Job = Box<dyn FnOnce(&Connection) -> Result<Made> + Send>;

#[derive(Clone)]
pub(crate) struct Writer {
    jobs: mpsc::Sender<Job>,
    done: Arc<Done>,
}

/// What the thread did.
#[derive(Default)]
struct Done {
    changes: Count,
    transactions: Count,
}

impl Writer {
    pub(crate) fn start(connection: Connection) -> Result<Self> {
        let (jobs, queue) = mpsc::channel(QUEUE);
        let done = Arc::new(Done::default());
        let counted = Arc::clone(&done);

        thread::Builder::new()
            .name("store-writer".to_owned())
            .spawn(move || work(&connection, queue, &counted))
            .map_err(|error| StoreError::file("the writer thread", error))?;

        Ok(Self { jobs, done })
    }

    /// How many changes there were, in how many transactions, and how many wait.
    pub(crate) fn counts(&self) -> (u64, u64, usize) {
        (
            self.done.changes.get(),
            self.done.transactions.get(),
            self.jobs.max_capacity() - self.jobs.capacity(),
        )
    }

    pub(crate) async fn write<T, E, F>(&self, change: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
        F: FnOnce(&mut Write<'_>) -> Result<T, E> + Send + 'static,
    {
        let (sender, receiver) = oneshot::channel();

        let job: Job = Box::new(move |connection| {
            let mut write = Write {
                connection,
                after_commit: Vec::new(),
            };
            connection.execute_batch("SAVEPOINT change")?;
            let outcome = catch_unwind(AssertUnwindSafe(|| change(&mut write)))
                .unwrap_or_else(|panic| Err(report_panic(panic.as_ref()).into()));
            let after_commit = write.after_commit;

            let undone = outcome.is_err();
            connection.execute_batch(if undone {
                "ROLLBACK TO change; RELEASE change"
            } else {
                "RELEASE change"
            })?;

            Ok(Made {
                after_commit: if undone { Vec::new() } else { after_commit },
                // The caller may have stopped waiting; the change is made anyway.
                reply: Box::new(move |committed| {
                    let _ = sender
                        .send(outcome.and_then(|value| committed.map(|()| value).map_err(E::from)));
                }),
            })
        });

        self.jobs.send(job).await.map_err(|_| StoreError::Closed)?;
        receiver.await.map_err(|_| StoreError::Closed)?
    }
}

fn work(connection: &Connection, mut queue: mpsc::Receiver<Job>, done: &Done) {
    while let Some(first) = queue.blocking_recv() {
        if let Err(error) = connection.execute_batch("BEGIN IMMEDIATE") {
            // Dropping the job tells its caller. There is nothing to undo.
            tracing::error!(%error, "cannot begin a transaction");
            continue;
        }

        let mut batch = Vec::new();
        let mut next = Some(first);
        let mut result = Ok(());

        while let Some(job) = next {
            match job(connection) {
                Ok(made) => batch.push(made),
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
            next = if batch.len() < BATCH {
                queue.try_recv().ok()
            } else {
                None
            };
        }

        done.transactions.add(1);
        done.changes.add(batch.len() as u64);
        finish(connection, batch, result);
    }

    if let Err(error) = connection.execute_batch("PRAGMA optimize") {
        tracing::warn!(%error, "cannot update the statistics of the database");
    }
}

/// Commits, unless `result` already is an error, and tells everyone.
fn finish(connection: &Connection, batch: Vec<Made>, result: Result<()>) {
    let result = result.and_then(|()| Ok(connection.execute_batch("COMMIT")?));

    if let Err(error) = &result {
        tracing::error!(%error, changes = batch.len(), "cannot store changes");

        if !connection.is_autocommit()
            && let Err(error) = connection.execute_batch("ROLLBACK")
        {
            tracing::error!(%error, "cannot undo changes");
        }
    }

    for Made {
        after_commit,
        reply,
    } in batch
    {
        if result.is_ok() {
            for action in after_commit {
                if let Err(panic) = catch_unwind(AssertUnwindSafe(action)) {
                    report_panic(panic.as_ref());
                }
            }
        }

        reply(result.clone());
    }
}

fn report_panic(panic: &(dyn Any + Send)) -> StoreError {
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("no message");
    tracing::error!(message, "a database operation panicked");

    StoreError::Panicked
}
