//! What the creature does when nobody expects it.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::{Instant, sleep};

use super::Mood;

/// Often enough for something so small.
const FRAME: Duration = Duration::from_millis(33);
/// How long it wiggles, as in the style.
const WIGGLES: Duration = Duration::from_millis(900);

/// Its eyes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Eyes {
    /// How far the left and the right one are open, up to 1.
    pub(super) open: [f64; 2],
    /// Where they look, away from the middle.
    pub(super) gaze: (f64, f64),
}

impl Default for Eyes {
    fn default() -> Self {
        Self {
            open: [1.0; 2],
            gaze: (0.0, 0.0),
        }
    }
}

/// Something that rises from it and is gone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Breath {
    pub(super) left: f64,
    pub(super) size: f64,
    pub(super) turn: f64,
}

/// The eyes do not close at the same time, but open together. All in milliseconds.
#[derive(Debug, Clone, Copy)]
struct Blink {
    closes: f64,
    lag: f64,
    holds: f64,
    opens: f64,
}

impl Blink {
    const fn new(lag: f64) -> Self {
        Self {
            closes: 200.0,
            lag,
            holds: 80.0,
            opens: 320.0,
        }
    }

    const fn sad() -> Self {
        Self {
            closes: 250.0,
            lag: 160.0,
            holds: 120.0,
            opens: 400.0,
        }
    }

    fn length(self) -> f64 {
        self.lag + self.closes + self.holds + self.opens
    }

    /// How far both are open.
    fn at(self, passed: f64) -> [f64; 2] {
        let opening = (passed - (self.length() - self.opens)) / self.opens;
        if opening > 0.0 {
            return [settling(opening); 2];
        }
        [0.0, self.lag].map(|lag| 1.0 - gentle((passed - lag) / self.closes))
    }
}

/// Begins and ends slowly.
fn gentle(part: f64) -> f64 {
    let part = part.clamp(0.0, 1.0);
    part * part * 2.0f64.mul_add(-part, 3.0)
}

/// Ends slowly.
fn settling(part: f64) -> f64 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}

fn between(least: f64, most: f64) -> f64 {
    rand::random::<f64>().mul_add(most - least, least)
}

async fn pause(least: f64, most: f64) {
    sleep(Duration::from_secs_f64(between(least, most) / 1_000.0)).await;
}

/// What can be seen of it. Belongs to the creature that is drawn.
#[derive(Clone, Copy)]
pub(super) struct Life {
    pub(super) mood: Mood,
    pub(super) eyes: Signal<Eyes>,
    pub(super) wiggles: Signal<bool>,
    pub(super) breath: Signal<Option<Breath>>,
}

impl Life {
    /// How many milliseconds it does nothing, at least and at most.
    pub(super) const fn rest(self) -> (f64, f64) {
        match self.mood {
            Mood::Idle => (2_500.0, 7_000.0),
            Mood::Sleeping => (3_500.0, 6_500.0),
            Mood::Lonely => (3_500.0, 9_000.0),
        }
    }

    pub(super) async fn rests(self) {
        let (least, most) = self.rest();
        pause(least, most).await;
    }

    /// Does one of the things it does. `luck` is below 1.
    pub(super) async fn acts(self, luck: f64) {
        match self.mood {
            Mood::Idle if luck < 4.0 / 7.0 => self.blinks(Blink::new(120.0)).await,
            Mood::Idle if luck < 5.0 / 7.0 => {
                self.blinks(Blink::new(80.0)).await;
                pause(200.0, 200.0).await;
                self.blinks(Blink::new(150.0)).await;
            }
            Mood::Idle if luck < 6.0 / 7.0 => self.looks_around().await,
            Mood::Idle => self.wiggle().await,
            Mood::Sleeping => {
                let breath = Breath {
                    left: between(8.0, 23.0),
                    size: between(12.0, 19.0),
                    turn: between(-15.0, 15.0),
                };
                self.breathes(breath, Duration::from_millis(3_200)).await;
            }
            Mood::Lonely if luck < 0.6 => self.blinks(Blink::sad()).await,
            Mood::Lonely if luck < 0.8 => {
                self.looks((-1.0, 3.0), 700.0).await;
                pause(2_000.0, 4_000.0).await;
                self.looks((0.0, 0.0), 600.0).await;
            }
            Mood::Lonely => {
                let sigh = Breath {
                    left: 0.0,
                    size: 5.0,
                    turn: 0.0,
                };
                self.breathes(sigh, Duration::from_millis(2_800)).await;
            }
        }
    }

    async fn blinks(mut self, blink: Blink) {
        plays(blink.length(), |passed| {
            self.eyes.write().open = blink.at(passed);
        })
        .await;
    }

    async fn looks(mut self, to: (f64, f64), length: f64) {
        let from = self.eyes.peek().gaze;
        plays(length, |passed| {
            let part = gentle(passed / length);
            let way = |from: f64, to: f64| (to - from).mul_add(part, from);
            self.eyes.write().gaze = (way(from.0, to.0), way(from.1, to.1));
        })
        .await;
    }

    async fn looks_around(self) {
        let side = if rand::random() { 3.0 } else { -3.0 };
        self.looks((side, -1.0), 500.0).await;
        pause(800.0, 1_800.0).await;
        self.looks((-side, 0.5), 600.0).await;
        pause(600.0, 1_400.0).await;
        self.looks((0.0, 0.0), 450.0).await;
    }

    async fn wiggle(mut self) {
        self.wiggles.set(true);
        sleep(WIGGLES).await;
        self.wiggles.set(false);
    }

    async fn breathes(mut self, breath: Breath, length: Duration) {
        self.breath.set(Some(breath));
        sleep(length).await;
        self.breath.set(None);
    }
}

/// Shows every frame of so many milliseconds, the last one always.
async fn plays(length: f64, mut show: impl FnMut(f64)) {
    let begin = Instant::now();
    loop {
        let passed = begin.elapsed().as_secs_f64() * 1_000.0;
        show(passed.min(length));
        if passed >= length {
            return;
        }
        sleep(FRAME).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(one: [f64; 2], other: [f64; 2]) -> bool {
        one.iter()
            .zip(other)
            .all(|(one, other)| (one - other).abs() < 1e-9)
    }

    #[test]
    fn a_blink_begins_and_ends_with_open_eyes() {
        for blink in [Blink::new(120.0), Blink::sad()] {
            assert!(is_near(blink.at(0.0), [1.0; 2]));
            assert!(is_near(blink.at(blink.length()), [1.0; 2]));
        }
    }

    #[test]
    fn the_right_eye_closes_after_the_left_one() {
        let blink = Blink::new(120.0);

        let [left, right] = blink.at(120.0);
        assert!(left < right);

        let both_closed = blink.lag + blink.closes;
        assert!(is_near(blink.at(both_closed), [0.0; 2]));
    }
}
