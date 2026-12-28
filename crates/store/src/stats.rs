use std::sync::atomic::{AtomicU64, Ordering};

/// How much the database has to do. The counts are since it was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// Changes that were asked for and made or refused.
    pub changes: u64,
    /// Transactions they were stored in. Fewer than changes if it is busy.
    pub transactions: u64,
    /// Changes that wait now.
    pub waiting_changes: usize,
    /// Reads that were made.
    pub reads: u64,
    /// Reads that wait for a connection now.
    pub waiting_reads: u64,
    /// Connections that read now.
    pub busy_readers: usize,
}

/// A number that threads count up together.
#[derive(Debug, Default)]
pub(crate) struct Count(AtomicU64);

impl Count {
    pub(crate) fn add(&self, count: u64) {
        self.0.fetch_add(count, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Counts one until the answer is dropped, also if whoever waits gives up.
    pub(crate) fn hold(&self) -> Held<'_> {
        self.add(1);
        Held(self)
    }
}

/// One that is counted as long as this lives.
pub(crate) struct Held<'a>(&'a Count);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::Relaxed);
    }
}
