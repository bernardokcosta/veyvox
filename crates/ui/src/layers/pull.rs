//! Pulling something down with a finger until it is gone.

use std::time::Duration;

use veyvox_client::time::Instant;

/// A finger is never quite still.
const DEAD: f64 = 6.0;
/// Let go below this, it goes.
const FAR: f64 = 100.0;
/// Let go faster than this, in pixels per millisecond, it goes too.
const FAST: f64 = 0.5;
/// But not after less than this.
const SHORT: f64 = 16.0;

/// A finger that is on the grip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pull {
    from: f64,
    since: Instant,
    now: f64,
    last: Instant,
    is_real: bool,
}

impl Pull {
    pub(super) const fn begin(y: f64, now: Instant) -> Self {
        Self {
            from: y,
            since: now,
            now: y,
            last: now,
            is_real: false,
        }
    }

    pub(super) fn follow(&mut self, y: f64, now: Instant) {
        self.now = y;
        self.last = now;
        self.is_real |= (y - self.from).abs() >= DEAD;
    }

    /// How far below its place it is shown.
    pub(super) fn offset(&self) -> f64 {
        if self.is_real {
            (self.now - self.from).max(0.0)
        } else {
            0.0
        }
    }

    /// Whether it goes if the finger is lifted now.
    pub(super) fn closes(&self) -> bool {
        let offset = self.offset();
        let time = self
            .last
            .duration_since(self.since)
            .max(Duration::from_millis(1));
        let speed = offset / (time.as_secs_f64() * 1000.0);
        offset > FAR || offset > SHORT && speed > FAST
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::far_and_slow(120.0, 2000, true)]
    #[case::not_far_and_slow(80.0, 2000, false)]
    #[case::not_far_but_fast(80.0, 100, true)]
    #[case::a_short_jerk(12.0, 5, false)]
    #[case::upwards(-200.0, 100, false)]
    fn it_goes_when_it_is_pulled_far_or_fast(
        #[case] distance: f64,
        #[case] milliseconds: u64,
        #[case] closes: bool,
    ) {
        let start = Instant::now();
        let mut pull = Pull::begin(500.0, start);
        pull.follow(
            500.0 + distance,
            start + Duration::from_millis(milliseconds),
        );

        assert_eq!(pull.closes(), closes);
    }

    #[test]
    fn a_tap_does_not_move_it() {
        let start = Instant::now();
        let mut pull = Pull::begin(500.0, start);
        pull.follow(505.0, start);
        assert!(pull.offset().abs() < f64::EPSILON);

        pull.follow(507.0, start);
        assert!((pull.offset() - 7.0).abs() < f64::EPSILON);
    }
}
