use std::{collections::VecDeque, time::Duration};

/// How often a small message asks how far away the server is.
pub(super) const PING: Duration = Duration::from_millis(250);
/// One without an answer for this long is lost.
const LOST_AFTER: Duration = Duration::from_secs(1);
/// Those that are looked at together: the last ten seconds.
const WINDOW: usize = 40;
/// How much a new round trip changes the one that is shown.
const NEWEST_SHARE: f64 = 0.2;

#[derive(Debug)]
struct Ping {
    sent_at: Duration,
    is_answered: bool,
}

/// How good the connection is, from small messages that the server answers.
#[derive(Debug, Default)]
pub(super) struct Meter {
    pings: VecDeque<Ping>,
    round_trip: Option<Duration>,
}

impl Meter {
    /// What stands in a ping of this moment.
    pub(super) const fn mark(now: Duration) -> f64 {
        now.as_secs_f64()
    }

    pub(super) fn sent(&mut self, now: Duration) {
        self.pings.push_back(Ping {
            sent_at: now,
            is_answered: false,
        });
        if self.pings.len() > WINDOW {
            self.pings.pop_front();
        }
    }

    #[expect(clippy::float_cmp, reason = "it is what was sent, or it is not")]
    pub(super) fn answered(&mut self, mark: f64, now: Duration) {
        let ping = self
            .pings
            .iter_mut()
            .find(|ping| Self::mark(ping.sent_at) == mark && !ping.is_answered);
        let Some(ping) = ping else {
            return;
        };
        ping.is_answered = true;
        let measured = now.saturating_sub(ping.sent_at);
        self.round_trip = Some(self.round_trip.map_or(measured, |before| {
            before.mul_f64(1.0 - NEWEST_SHARE) + measured.mul_f64(NEWEST_SHARE)
        }));
    }

    /// The round trip in milliseconds and what got lost in percent, once they are known.
    pub(super) fn read(&self, now: Duration) -> Option<(u32, u32)> {
        let round_trip = self.round_trip?;
        let settled = self
            .pings
            .iter()
            .filter(|ping| ping.is_answered || now.saturating_sub(ping.sent_at) > LOST_AFTER);
        let (mut count, mut lost) = (0_u32, 0_u32);
        for ping in settled {
            count += 1;
            lost += u32::from(!ping.is_answered);
        }
        let half = Duration::from_micros(500);
        let milliseconds = u32::try_from((round_trip + half).as_millis()).unwrap_or(u32::MAX);
        let count = count.max(1);
        Some((milliseconds, (100 * lost + count / 2) / count))
    }

    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn nothing_is_known_before_the_first_answer() {
        let mut meter = Meter::default();
        meter.sent(at(0));
        assert_eq!(meter.read(at(5_000)), None);
    }

    #[test]
    fn the_round_trip_follows_slowly_and_what_is_lost_counts() {
        let mut meter = Meter::default();
        meter.sent(at(0));
        meter.answered(Meter::mark(at(0)), at(40));
        assert_eq!(meter.read(at(40)), Some((40, 0)));

        meter.sent(at(250));
        meter.answered(Meter::mark(at(250)), at(390));
        // The same answer twice changes nothing.
        meter.answered(Meter::mark(at(250)), at(990));
        assert_eq!(meter.read(at(400)), Some((60, 0)));

        meter.sent(at(500));
        meter.sent(at(750));
        assert_eq!(meter.read(at(1_400)), Some((60, 0)));
        assert_eq!(meter.read(at(1_600)), Some((60, 33)));
        assert_eq!(meter.read(at(1_800)), Some((60, 50)));
    }
}
