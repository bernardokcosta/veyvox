//! How often something may be done.

use std::{collections::HashMap, hash::Hash, time::Instant};

use parking_lot::Mutex;

use crate::Refusal;

/// Keys a limit remembers. Buckets that are full again are forgotten first.
const MAX_KEYS: usize = 10_000;
/// How long a new key waits while every remembered one is in use.
const CROWDED_WAIT_MS: u64 = 1000;

/// One token bucket for each key: `capacity` at once, then `per_second` more.
pub struct Limit<K> {
    capacity: f64,
    per_second: f64,
    buckets: Mutex<HashMap<K, Bucket>>,
}

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

impl<K: Eq + Hash> Limit<K> {
    /// A limit of `capacity` at once and `per_second` in the long run.
    #[must_use]
    pub fn new(capacity: u32, per_second: f64) -> Self {
        Self {
            capacity: f64::from(capacity),
            per_second,
            buckets: Mutex::default(),
        }
    }

    /// Takes one token.
    ///
    /// # Errors
    ///
    /// Refuses if there is none, and says when there will be.
    pub fn take(&self, key: K) -> Result<(), Refusal> {
        self.take_at(key, Instant::now()).map_err(Refusal::too_fast)
    }

    /// Gives back a token that turned out not to count.
    pub fn refund(&self, key: &K) {
        if let Some(bucket) = self.buckets.lock().get_mut(key) {
            bucket.tokens = (bucket.tokens + 1.0).min(self.capacity);
        }
    }

    fn take_at(&self, key: K, now: Instant) -> Result<(), u64> {
        let mut buckets = self.buckets.lock();

        if buckets.len() >= MAX_KEYS && !buckets.contains_key(&key) {
            buckets.retain(|_, bucket| self.refilled(*bucket, now) < self.capacity);
            if buckets.len() >= MAX_KEYS {
                return Err(CROWDED_WAIT_MS);
            }
        }

        let bucket = buckets.entry(key).or_insert(Bucket {
            tokens: self.capacity,
            at: now,
        });
        *bucket = Bucket {
            tokens: self.refilled(*bucket, now),
            at: now,
        };

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            return Ok(());
        }

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a short positive wait"
        )]
        let wait = ((1.0 - bucket.tokens) / self.per_second * 1000.0).ceil() as u64;
        Err(wait)
    }

    fn refilled(&self, bucket: Bucket, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(bucket.at).as_secs_f64();
        elapsed
            .mul_add(self.per_second, bucket.tokens)
            .min(self.capacity)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_burst_passes_and_the_next_one_waits_for_a_token() {
        let limit = Limit::new(2, 0.5);
        let now = Instant::now();

        assert_eq!(
            [
                limit.take_at("a", now),
                limit.take_at("a", now),
                limit.take_at("a", now)
            ],
            [Ok(()), Ok(()), Err(2000)]
        );
        assert_eq!(limit.take_at("a", now + Duration::from_secs(2)), Ok(()));
    }

    #[test]
    fn one_key_does_not_use_up_another() {
        let limit = Limit::new(1, 1.0);
        let now = Instant::now();
        limit.take_at("a", now).unwrap();

        assert_eq!(limit.take_at("b", now), Ok(()));
    }

    #[test]
    fn a_refunded_token_can_be_used_again() {
        let limit = Limit::new(1, 1.0);
        let now = Instant::now();
        limit.take_at("a", now).unwrap();
        limit.refund(&"a");

        assert_eq!(limit.take_at("a", now), Ok(()));
    }

    #[test]
    fn many_keys_do_not_grow_it_without_end() {
        let limit = Limit::new(1, 1.0);
        let now = Instant::now();
        for key in 0..MAX_KEYS {
            limit.take_at(key, now).unwrap();
        }

        assert_eq!(limit.take_at(MAX_KEYS, now), Err(CROWDED_WAIT_MS));
        assert_eq!(
            limit.take_at(MAX_KEYS, now + Duration::from_secs(1)),
            Ok(())
        );
        assert_eq!(limit.buckets.lock().len(), 1);
    }
}
