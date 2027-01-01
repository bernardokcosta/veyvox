//! Keeps the pictures somebody gets in one size when their connection only stumbles.
//!
//! mediasoup sends the largest size that fits what it believes the connection to carry. At the
//! smallest delay it takes that to be 85 % of what goes through at the moment, which is always
//! less than a shared screen needs that is most of it. The screen became small and, a few
//! tenths of a second later, large again: on a usual network so often that it flickered.
//!
//! So a connection is taken to carry what it carried a moment ago, until it shows for more than
//! an instant that it does not. Then the screen becomes small, and stays so for a while.

use std::{collections::VecDeque, time::Duration};

use tokio::time::Instant;

use super::LOWEST_BITRATE;

/// How often connections are looked at. Browsers report about as often.
pub(super) const CHECK_EVERY: Duration = Duration::from_secs(1);
/// How many of the last looks count: what was usual before that may not be any more.
const REMEMBERED: usize = 30;
/// A part of the packets that gets lost only where there are too many of them.
const MUCH_LOST: f64 = 0.1;
/// So many seconds more than usual is a packet under way when it waits behind others.
const MUCH_LATER: f64 = 0.15;
/// How many looks in a row have to be bad. One is a stumble.
const PATIENCE: u32 = 2;
/// How much more than what goes through is kept free, for a picture that changes a lot.
const SPARE_PERCENT: u64 = 125;
/// Changes of fewer percent than this are not worth telling anybody.
const NOTABLE_PERCENT: u64 = 10;
/// How long a screen stays small after the connection was too narrow for it. Twice as long
/// each time, so that one that is just too narrow does not go up and down forever.
const FIRST_PAUSE: Duration = Duration::from_secs(10);
const LONGEST_PAUSE: Duration = Duration::from_secs(80);
/// After so long without trouble, the next one is the first again.
const FORGIVEN_AFTER: Duration = Duration::from_secs(120);

/// How a connection does at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Look {
    /// How many reports there were from the other end. Without a new one nothing is new.
    pub(super) reports: u64,
    /// What mediasoup believes it to carry, in bits a second.
    pub(super) believed: u64,
    /// What goes through of pictures, in bits a second.
    pub(super) sent: u64,
    /// The part of the packets that got lost, from 0 to 1.
    pub(super) lost: f64,
    /// How long a packet and its answer take, in seconds.
    pub(super) delay: Option<f64>,
}

/// What is known of the connection to somebody.
#[derive(Debug)]
pub(super) struct Steady {
    reports: u64,
    sent: VecDeque<u64>,
    delays: VecDeque<f64>,
    least: u64,
    bad_looks: u32,
    last_trouble: Option<Instant>,
    pause: Duration,
    small_until: Option<Instant>,
    is_small: bool,
}

impl Default for Steady {
    fn default() -> Self {
        Self {
            reports: 0,
            sent: VecDeque::new(),
            delays: VecDeque::new(),
            least: LOWEST_BITRATE.into(),
            bad_looks: 0,
            last_trouble: None,
            pause: FIRST_PAUSE,
            small_until: None,
            is_small: false,
        }
    }
}

impl Steady {
    /// What the connection is taken to carry at least, in bits a second.
    pub(super) const fn least(&self) -> u64 {
        self.least
    }

    /// Whether a screen has to stay small, as of the last look.
    pub(super) const fn is_small(&self) -> bool {
        self.is_small
    }

    pub(super) fn take(&mut self, look: Look, now: Instant) {
        self.learn(look, now);
        self.is_small = self.small_until.is_some_and(|until| now < until);
    }

    fn learn(&mut self, look: Look, now: Instant) {
        if look.reports == self.reports {
            return;
        }
        self.reports = look.reports;

        let usual = self.delays.iter().copied().reduce(f64::min);
        let is_late = look
            .delay
            .zip(usual)
            .is_some_and(|(delay, usual)| delay > usual + MUCH_LATER);
        if let Some(delay) = look.delay {
            remember(&mut self.delays, delay);
        }
        if is_late || look.lost > MUCH_LOST {
            self.bad_looks += 1;
            if self.bad_looks >= PATIENCE {
                self.give_way(now);
            }
            return;
        }

        self.bad_looks = 0;
        remember(&mut self.sent, look.sent);
        let most = self.sent.iter().copied().max().unwrap_or_default();
        let least = (most * SPARE_PERCENT / 100)
            .min(look.believed)
            .max(LOWEST_BITRATE.into());
        if least.abs_diff(self.least) * 100 > self.least * NOTABLE_PERCENT {
            self.least = least;
        }
    }

    fn give_way(&mut self, now: Instant) {
        let is_first = self
            .last_trouble
            .is_none_or(|before| now.duration_since(before) > FORGIVEN_AFTER);
        if is_first {
            self.pause = FIRST_PAUSE;
        } else if !self.is_small {
            self.pause = (self.pause * 2).min(LONGEST_PAUSE);
        }
        self.last_trouble = Some(now);
        self.small_until = Some(now + self.pause);
        self.sent.clear();
        self.least = LOWEST_BITRATE.into();
    }
}

fn remember<T>(those: &mut VecDeque<T>, one: T) {
    if those.len() == REMEMBERED {
        those.pop_front();
    }
    those.push_back(one);
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const SHARE: u64 = 10_000_000;
    const PLENTY: u64 = 28_000_000;
    const LOWEST: u64 = LOWEST_BITRATE as u64;

    /// A connection that is looked at once a second.
    struct Scene {
        steady: Steady,
        reports: u64,
        now: Instant,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                steady: Steady::default(),
                reports: 0,
                now: Instant::now(),
            }
        }

        fn look(&mut self, look: Look) {
            self.reports += 1;
            self.now += CHECK_EVERY;
            let reports = self.reports;
            self.steady.take(Look { reports, ..look }, self.now);
        }

        fn fine(&mut self, times: u32) {
            for _ in 0..times {
                self.look(FINE);
            }
        }

        fn is_small(&self) -> bool {
            self.steady.is_small()
        }
    }

    const FINE: Look = Look {
        reports: 0,
        believed: PLENTY,
        sent: SHARE,
        lost: 0.0,
        delay: Some(0.03),
    };
    const LOSING: Look = Look { lost: 0.3, ..FINE };
    const LATE: Look = Look {
        delay: Some(0.4),
        ..FINE
    };

    #[test]
    fn a_connection_keeps_what_it_carried_and_some_more() {
        let mut scene = Scene::new();
        assert_eq!(scene.steady.least(), LOWEST);

        scene.fine(1);

        assert_eq!(scene.steady.least(), SHARE * 5 / 4);
        assert!(!scene.is_small());
    }

    #[test]
    fn it_is_never_taken_to_carry_more_than_was_measured() {
        let mut scene = Scene::new();

        scene.look(Look {
            believed: 11_000_000,
            ..FINE
        });

        assert_eq!(scene.steady.least(), 11_000_000);
    }

    #[rstest]
    #[case::packets_are_lost(LOSING)]
    #[case::they_wait_behind_others(LATE)]
    fn one_stumble_changes_nothing(#[case] bad: Look) {
        let mut scene = Scene::new();
        scene.fine(3);

        for _ in 0..5 {
            scene.look(bad);
            assert_eq!(scene.steady.least(), SHARE * 5 / 4);
            assert!(!scene.is_small());
            scene.fine(1);
        }
    }

    #[rstest]
    #[case::packets_are_lost(LOSING)]
    #[case::they_wait_behind_others(LATE)]
    fn trouble_that_lasts_makes_room_at_once(#[case] bad: Look) {
        let mut scene = Scene::new();
        scene.fine(3);

        scene.look(bad);
        scene.look(bad);

        assert_eq!(scene.steady.least(), LOWEST);
        assert!(scene.is_small());
    }

    #[test]
    fn a_small_screen_is_kept_steady_too() {
        let mut scene = Scene::new();
        scene.fine(3);
        scene.look(LOSING);
        scene.look(LOSING);

        scene.look(Look {
            sent: 1_200_000,
            ..FINE
        });

        assert_eq!(scene.steady.least(), 1_500_000);
        assert!(scene.is_small());
    }

    /// How long a screen is small after trouble.
    fn pause(scene: &mut Scene) -> u32 {
        scene.look(LOSING);
        scene.look(LOSING);
        let mut seconds = 0;
        while scene.is_small() {
            scene.fine(1);
            seconds += 1;
        }
        seconds
    }

    #[test]
    fn each_time_it_waits_longer_up_to_a_limit() {
        let mut scene = Scene::new();
        scene.fine(3);

        let pauses: Vec<_> = (0..5).map(|_| pause(&mut scene)).collect();

        assert_eq!(pauses, [10, 20, 40, 80, 80]);
    }

    #[test]
    fn old_trouble_is_forgotten() {
        let mut scene = Scene::new();
        scene.fine(3);
        pause(&mut scene);
        pause(&mut scene);

        scene.fine(121);

        assert_eq!(pause(&mut scene), 10);
    }

    #[test]
    fn a_way_that_became_longer_is_usual_after_a_while() {
        let mut scene = Scene::new();
        scene.fine(3);

        for _ in 0..REMEMBERED {
            scene.look(LATE);
        }
        scene.look(LATE);
        scene.look(LATE);

        assert_eq!(scene.steady.least(), SHARE * 5 / 4);
    }

    #[test]
    fn without_a_report_nothing_is_known() {
        let mut scene = Scene::new();
        scene.fine(3);

        for _ in 0..5 {
            scene.now += CHECK_EVERY;
            let reports = scene.reports;
            scene.steady.take(Look { reports, ..LOSING }, scene.now);
        }

        assert_eq!(scene.steady.least(), SHARE * 5 / 4);
        assert!(!scene.is_small());
    }

    #[test]
    fn small_changes_are_not_told() {
        let mut scene = Scene::new();
        scene.fine(1);

        scene.look(Look {
            sent: SHARE + 500_000,
            ..FINE
        });

        assert_eq!(scene.steady.least(), SHARE * 5 / 4);
    }
}
