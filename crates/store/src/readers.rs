//! Connections that only read. They see the last stored state and never wait for
//! the writer.

use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::Connection;
use tokio::{sync::Semaphore, task};

use crate::{Result, StoreError, stats::Count};

#[derive(Clone)]
pub(crate) struct Readers {
    idle: Arc<Mutex<Vec<Connection>>>,
    available: Arc<Semaphore>,
    connections: usize,
    reads: Arc<Count>,
    waiting: Arc<Count>,
}

impl Readers {
    pub(crate) fn new(connections: Vec<Connection>) -> Self {
        Self {
            available: Arc::new(Semaphore::new(connections.len())),
            connections: connections.len(),
            reads: Arc::default(),
            waiting: Arc::default(),
            idle: Arc::new(Mutex::new(connections)),
        }
    }

    /// How many reads there were, how many wait, and how many connections are busy.
    pub(crate) fn counts(&self) -> (u64, u64, usize) {
        (
            self.reads.get(),
            self.waiting.get(),
            self.connections - self.available.available_permits(),
        )
    }

    pub(crate) async fn read<T, E, F>(&self, query: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
        F: FnOnce(&Connection) -> Result<T, E> + Send + 'static,
    {
        let waiting = self.waiting.hold();
        let permit = Arc::clone(&self.available)
            .acquire_owned()
            .await
            .map_err(|_| StoreError::Closed)?;
        drop(waiting);
        self.reads.add(1);
        let idle = Arc::clone(&self.idle);

        task::spawn_blocking(move || {
            let lent = Lent::take(&idle).ok_or(StoreError::Closed)?;
            let result = query(&lent);
            drop(lent);
            drop(permit);
            result
        })
        .await
        .map_err(|error| {
            if error.is_panic() {
                StoreError::Panicked
            } else {
                StoreError::Closed
            }
        })?
    }
}

/// A connection that goes back when dropped, also when the query panics.
struct Lent<'a> {
    connection: Option<Connection>,
    idle: &'a Mutex<Vec<Connection>>,
}

impl<'a> Lent<'a> {
    fn take(idle: &'a Mutex<Vec<Connection>>) -> Option<Self> {
        let connection = idle.lock().unwrap_or_else(PoisonError::into_inner).pop()?;
        Some(Self {
            connection: Some(connection),
            idle,
        })
    }
}

impl std::ops::Deref for Lent<'_> {
    type Target = Connection;

    #[expect(clippy::expect_used, reason = "only drop takes the connection out")]
    fn deref(&self) -> &Connection {
        self.connection.as_ref().expect("a lent connection")
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        idle.extend(self.connection.take());
    }
}
