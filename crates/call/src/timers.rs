//! Things to do later.

use std::time::Duration;

/// What is due when. Time is counted from any fixed moment, the same one everywhere.
#[derive(Debug)]
pub(crate) struct Timers<T> {
    due: Vec<(Duration, T)>,
}

impl<T> Default for Timers<T> {
    fn default() -> Self {
        Self { due: Vec::new() }
    }
}

impl<T: PartialEq> Timers<T> {
    /// Does something at a time, and not when it was to be done before.
    pub(crate) fn set(&mut self, at: Duration, what: T) {
        self.cancel(&what);
        self.due.push((at, what));
    }

    pub(crate) fn cancel(&mut self, what: &T) {
        self.due.retain(|(_, waiting)| waiting != what);
    }

    pub(crate) fn keep(&mut self, mut stays: impl FnMut(&T) -> bool) {
        self.due.retain(|(_, waiting)| stays(waiting));
    }

    pub(crate) fn is_set(&self, what: &T) -> bool {
        self.due.iter().any(|(_, waiting)| waiting == what)
    }

    /// When the next is due.
    pub(crate) fn next(&self) -> Option<Duration> {
        self.due.iter().map(|(at, _)| *at).min()
    }

    /// Takes the first of those that are due.
    pub(crate) fn take(&mut self, now: Duration) -> Option<T> {
        let (place, _) = self
            .due
            .iter()
            .enumerate()
            .filter(|(_, (at, _))| *at <= now)
            .min_by_key(|(_, (at, _))| *at)?;
        Some(self.due.remove(place).1)
    }
}
