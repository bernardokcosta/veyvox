//! How much may be on its way to a player.
//!
//! The usual answer takes any lost packet as a sign of a full network and sends less.
//! On Wi-Fi packets get lost all the time, and a game sends little, at a steady rate:
//! with the usual answer, 2 % of loss made gaps of 72 ms, without it 26 ms. So here the
//! window stays as it is, until so much is lost that the network must be full.

use std::{
    any::Any,
    sync::Arc,
    time::{Duration, Instant},
};

use wtransport::quinn::congestion::{Controller, ControllerFactory};

/// More than any game has on its way.
const FULL: u64 = 128 * 1024;
/// A few packets. Less would stop the game, not slow it down.
const SMALLEST: u64 = 8 * 1024;
/// How long what is sent and what gets lost is counted before the window changes.
const ROUND: Duration = Duration::from_secs(1);
/// Bad Wi-Fi loses less than one packet in this many.
const LOST_ONE_IN: u64 = 5;

/// A window that only a full network makes smaller.
#[derive(Debug, Clone)]
pub(crate) struct Steady {
    window: u64,
    since: Instant,
    sent: u64,
    lost: u64,
}

impl Steady {
    fn new(now: Instant) -> Self {
        Self {
            window: FULL,
            since: now,
            sent: 0,
            lost: 0,
        }
    }

    fn judge(&mut self, now: Instant) {
        if now.saturating_duration_since(self.since) < ROUND {
            return;
        }

        self.window = if self.lost * LOST_ONE_IN > self.sent {
            (self.window / 2).max(SMALLEST)
        } else {
            (self.window * 2).min(FULL)
        };
        self.since = now;
        self.sent = 0;
        self.lost = 0;
    }
}

impl Controller for Steady {
    fn on_sent(&mut self, now: Instant, bytes: u64, _last_packet_number: u64) {
        self.judge(now);
        self.sent += bytes;
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        _sent: Instant,
        _is_persistent_congestion: bool,
        lost_bytes: u64,
    ) {
        self.judge(now);
        self.lost += lost_bytes;
    }

    fn on_mtu_update(&mut self, _new_mtu: u16) {}

    fn window(&self) -> u64 {
        self.window
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }

    fn initial_window(&self) -> u64 {
        FULL
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

/// Makes one for each connection.
#[derive(Debug)]
pub(crate) struct SteadyFactory;

impl ControllerFactory for SteadyFactory {
    fn build(self: Arc<Self>, now: Instant, _current_mtu: u16) -> Box<dyn Controller> {
        Box::new(Steady::new(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second in which that many of a hundred packets get lost.
    fn second(window: &mut Steady, now: &mut Instant, lost: u64) {
        window.sent += 100 * 1000;
        window.lost += lost * 1000;
        *now += ROUND;
        window.judge(*now);
    }

    #[test]
    fn losing_some_packets_changes_nothing() {
        let mut now = Instant::now();
        let mut window = Steady::new(now);

        for _ in 0..60 {
            second(&mut window, &mut now, 10);
        }

        assert_eq!(window.window(), FULL);
    }

    #[test]
    fn a_full_network_gets_less_until_it_recovers() {
        let mut now = Instant::now();
        let mut window = Steady::new(now);

        for _ in 0..10 {
            second(&mut window, &mut now, 40);
        }
        assert_eq!(window.window(), SMALLEST);

        for _ in 0..10 {
            second(&mut window, &mut now, 0);
        }
        assert_eq!(window.window(), FULL);
    }
}
