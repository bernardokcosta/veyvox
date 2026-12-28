//! How much one player may send.

use std::time::{Duration, Instant};

/// Messages a second: 128 inputs, 128 snapshots of somebody who runs the match, and
/// as much again for the game's own things.
const MESSAGES_PER_SECOND: f64 = 400.0;
/// Bytes a second.
const BYTES_PER_SECOND: f64 = 512.0 * 1024.0;
/// How much of it may come at once, in seconds: a network that stalls delivers
/// everything it held back in one go.
const BURST: f64 = 1.0;

/// What a player has left.
pub(crate) struct Pace {
    messages: f64,
    bytes: f64,
    at: Instant,
}

impl Pace {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            messages: MESSAGES_PER_SECOND * BURST,
            bytes: BYTES_PER_SECOND * BURST,
            at: now,
        }
    }

    /// Counts a message. Otherwise says how long until it may go.
    pub(crate) fn take(&mut self, length: usize, now: Instant) -> Result<(), Duration> {
        let passed = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        self.messages =
            (self.messages + passed * MESSAGES_PER_SECOND).min(MESSAGES_PER_SECOND * BURST);
        self.bytes = (self.bytes + passed * BYTES_PER_SECOND).min(BYTES_PER_SECOND * BURST);

        let length = f64::from(u32::try_from(length).unwrap_or(u32::MAX));
        let wait = ((1.0 - self.messages) / MESSAGES_PER_SECOND)
            .max((length - self.bytes) / BYTES_PER_SECOND);
        if wait > 0.0 {
            return Err(Duration::from_secs_f64(wait));
        }

        self.messages -= 1.0;
        self.bytes -= length;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_at_full_speed_never_waits() {
        let start = Instant::now();
        let mut pace = Pace::new(start);

        for message in 0..128 * 2 * 60 {
            let now = start + Duration::from_secs(1) / (128 * 2) * message;
            assert_eq!(pace.take(850, now), Ok(()));
        }
    }

    #[test]
    fn too_many_messages_wait_for_their_turn() {
        let now = Instant::now();
        let mut pace = Pace::new(now);
        for _ in 0..400 {
            pace.take(10, now).unwrap();
        }

        let wait = pace.take(10, now).unwrap_err();

        assert_eq!(wait, Duration::from_micros(2500));
        assert_eq!(pace.take(10, now + wait), Ok(()));
    }

    #[test]
    fn too_many_bytes_wait_as_well() {
        let now = Instant::now();
        let mut pace = Pace::new(now);
        for _ in 0..32 {
            pace.take(16 * 1024, now).unwrap();
        }

        assert!(pace.take(16 * 1024, now).is_err());
    }
}
