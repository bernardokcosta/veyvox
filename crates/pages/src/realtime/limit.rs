use std::time::Duration;

/// What the server takes from one player in a second.
const MESSAGES: f64 = 400.0;
const BYTES: f64 = 512.0 * 1024.0;

/// Holds back what the server would not take, with a second's worth at once.
#[derive(Debug)]
pub(super) struct Limit {
    messages: f64,
    bytes: f64,
    last: Duration,
}

impl Limit {
    pub(super) const fn new(now: Duration) -> Self {
        Self {
            messages: MESSAGES,
            bytes: BYTES,
            last: now,
        }
    }

    /// Whether a message of this size may go now.
    pub(super) fn take(&mut self, size: usize, now: Duration) -> bool {
        let seconds = now.saturating_sub(self.last).as_secs_f64();
        self.last = now;
        self.messages = seconds.mul_add(MESSAGES, self.messages).min(MESSAGES);
        self.bytes = seconds.mul_add(BYTES, self.bytes).min(BYTES);
        let size = f64::from(u32::try_from(size).unwrap_or(u32::MAX));
        if self.messages < 1.0 || self.bytes < size {
            return false;
        }
        self.messages -= 1.0;
        self.bytes -= size;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_messages_go_as_the_server_takes() {
        let mut limit = Limit::new(Duration::ZERO);
        let sent = (0..500).filter(|_| limit.take(10, Duration::ZERO)).count();
        assert_eq!(sent, 400);
        assert!(limit.take(10, Duration::from_micros(2_500)));
        assert!(!limit.take(10, Duration::from_micros(2_500)));
    }

    #[test]
    fn many_bytes_count_too() {
        let mut limit = Limit::new(Duration::ZERO);
        let sent = (0..100)
            .filter(|_| limit.take(16 * 1024, Duration::ZERO))
            .count();
        assert_eq!(sent, 32);
    }
}
