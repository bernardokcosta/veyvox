use std::sync::atomic::{AtomicU64, Ordering};

use crate::clock;

/// 2024-01-01, where the time in an id starts.
const EPOCH: i64 = 1_704_067_200_000;
const WORKER_BITS: u32 = 10;
const SEQUENCE_BITS: u32 = 12;

/// Makes snowflakes: 42 bits of time, 10 of the instance, 12 of a sequence.
///
/// Ids always grow, also when the clock goes back or more than 4096 are made in a
/// millisecond: they borrow from the time to come then.
pub struct IdGenerator {
    worker: u64,
    /// Time and sequence of the last id, as one number.
    last: AtomicU64,
}

impl IdGenerator {
    /// `newest` is the highest id there is, so that the next ones are higher.
    pub(crate) const fn new(worker: u16, newest: u64) -> Self {
        let time = newest >> (WORKER_BITS + SEQUENCE_BITS);

        Self {
            worker: (worker as u64) & ((1 << WORKER_BITS) - 1),
            last: AtomicU64::new((time + 1) << SEQUENCE_BITS),
        }
    }

    /// The next id, as the type `of` makes of it: `ids.next(MessageId::new)`.
    pub fn next<T>(&self, of: impl FnOnce(u64) -> T) -> T {
        of(self.next_at(clock::now()))
    }

    fn next_at(&self, now: i64) -> u64 {
        let earliest = (now - EPOCH).max(0).unsigned_abs() << SEQUENCE_BITS;
        let next = |last: u64| earliest.max(last + 1);

        let last = self
            .last
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                Some(next(last))
            })
            .unwrap_or_else(|last| last);
        let id = next(last);
        let sequence = id & ((1 << SEQUENCE_BITS) - 1);

        ((id >> SEQUENCE_BITS) << (WORKER_BITS + SEQUENCE_BITS))
            | (self.worker << SEQUENCE_BITS)
            | sequence
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = EPOCH + 1000;

    #[test]
    fn an_id_holds_the_time_the_worker_and_a_sequence() {
        let ids = IdGenerator::new(7, 0);

        assert_eq!(ids.next_at(NOW), (1000 << 22) | (7 << 12));
        assert_eq!(ids.next_at(NOW), (1000 << 22) | (7 << 12) | 1);
    }

    #[test]
    fn ids_grow_when_the_clock_goes_back_and_when_a_millisecond_is_full() {
        let ids = IdGenerator::new(1023, 0);
        let made: Vec<_> = (0..10_000).map(|index| ids.next_at(NOW - index)).collect();

        assert!(made.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn the_first_id_is_above_the_newest_there_is() {
        let newest = (5000 << 22) | (3 << 12) | 9;

        assert!(IdGenerator::new(1, newest).next_at(NOW) > newest);
    }
}
