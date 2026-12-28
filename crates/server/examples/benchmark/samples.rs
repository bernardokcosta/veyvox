//! Durations, and what is said about them.

use std::time::Duration;

use serde_json::{Value, json};

/// How long something took, each time.
#[derive(Default)]
pub struct Samples(Vec<Duration>);

impl Samples {
    pub fn add(&mut self, duration: Duration) {
        self.0.push(duration);
    }

    pub fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    /// In milliseconds, `null` if there are none.
    pub fn summary(mut self) -> Value {
        self.0.sort_unstable();
        let Some(longest) = self.0.last() else {
            return Value::Null;
        };
        json!({
            "count": self.0.len(),
            "p50": milliseconds(self.at(50)),
            "p95": milliseconds(self.at(95)),
            "p99": milliseconds(self.at(99)),
            "max": milliseconds(*longest),
        })
    }

    /// The smallest one that at least `percent` of them do not exceed.
    fn at(&self, percent: usize) -> Duration {
        let rank = (self.0.len() * percent).div_ceil(100);
        self.0
            .get(rank.saturating_sub(1))
            .copied()
            .unwrap_or_default()
    }
}

pub fn milliseconds(duration: Duration) -> f64 {
    (duration.as_secs_f64() * 1_000_000.0).round() / 1000.0
}
