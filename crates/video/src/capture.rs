//! What cameras and screens have in common.

use std::time::{Duration, Instant};

use crate::Size;

/// Why a camera or a screen cannot be captured, or not any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    /// The system or the person does not allow it.
    #[error("it is not allowed")]
    Denied,
    /// The person was asked what it should be, and chose nothing.
    #[error("nothing was chosen")]
    Cancelled,
    /// It is not there, or not any more.
    #[error("it is not there")]
    Missing,
    /// Something else uses it alone.
    #[error("something else uses it")]
    Busy,
    /// Anything else. The log says more.
    #[error("it failed")]
    Failed,
}

/// How large and how often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// What pictures have to fit into. `None` for as large as they are.
    pub most: Option<Size>,
    /// Pictures per second, at most.
    pub rate: u32,
}

impl Plan {
    /// How large pictures of this size become. Sides are even, as codecs need them.
    pub(crate) fn size_of(self, whole: Size) -> Size {
        self.most.map_or(whole, |most| whole.fit_into(most)).even()
    }

    /// The time from one picture to the next.
    pub(crate) fn pause(self) -> Duration {
        Duration::from_secs(1) / self.rate.max(1)
    }
}

/// A picture that is this much too early is as good as one that is in time.
const EARLY: Duration = Duration::from_millis(2);
/// For how long a picture is given again and again after the last change, so that what an
/// encoder made of it becomes sharp.
const SHARPENING: Duration = Duration::from_millis(500);
/// How often a picture that does not change is given after that, for whoever comes later and
/// for the connection to know that it goes on.
const STILL: Duration = Duration::from_secs(1);

/// Decides which pictures of a screen are passed on, and when one is given again.
#[derive(Debug)]
pub(crate) struct Cadence {
    plan: Plan,
    /// When the next picture is due.
    next: Option<Instant>,
    /// When it last changed.
    changed: Option<Instant>,
    given: Option<Instant>,
}

impl Cadence {
    pub(crate) fn new(plan: Plan) -> Self {
        Self {
            plan,
            next: None,
            changed: None,
            given: None,
        }
    }

    pub(crate) fn set(&mut self, plan: Plan) {
        if plan.rate != self.plan.rate {
            self.next = None;
        }
        self.plan = plan;
    }

    /// When a new picture is passed on. `None` for at once.
    pub(crate) fn due(&self) -> Option<Instant> {
        let early = EARLY.min(self.plan.pause() / 4);
        self.next?.checked_sub(early)
    }

    /// Whether a new picture is passed on now. If not, there will be a better one.
    pub(crate) fn is_due(&self, now: Instant) -> bool {
        self.due().is_none_or(|due| now >= due)
    }

    /// A new picture was passed on.
    pub(crate) fn changed(&mut self, now: Instant) {
        let pause = self.plan.pause();
        // After a longer time without any there is nothing to catch up with.
        self.next = Some(match self.next {
            Some(next) if now.saturating_duration_since(next) <= pause => next + pause,
            _ => now + pause,
        });
        self.changed = Some(now);
        self.given = Some(now);
    }

    /// When the last picture is given again if there is no new one.
    pub(crate) fn again(&self) -> Option<Instant> {
        let (changed, given) = (self.changed?, self.given?);
        let is_sharp = given.saturating_duration_since(changed) >= SHARPENING;
        let pause = self.plan.pause();
        // A screen has its own rate, so the next picture can come a little later than it is due.
        // One that is given again just before it costs as much, and nobody sees it.
        let wait = if is_sharp {
            STILL
        } else if given == changed {
            pause * 3 / 2
        } else {
            pause
        };
        Some(given + wait)
    }

    /// The last picture was given again.
    pub(crate) fn repeated(&mut self, now: Instant) {
        self.given = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn plan(rate: u32) -> Plan {
        Plan { most: None, rate }
    }

    /// How many pictures are passed on in a second if a screen has so many.
    fn passed(screen: u32, rate: u32) -> usize {
        let start = Instant::now();
        let mut cadence = Cadence::new(plan(rate));
        (0..screen)
            .filter(|&number| {
                let now = start + Duration::from_secs(1) * number / screen;
                let is_due = cadence.is_due(now);
                if is_due {
                    cadence.changed(now);
                }
                is_due
            })
            .count()
    }

    #[rstest]
    #[case::all(60, 60, 60)]
    #[case::every_other(60, 30, 30)]
    #[case::of_a_fast_screen(144, 60, 60)]
    #[case::no_more_than_there_are(30, 60, 30)]
    fn as_many_pictures_as_wanted_are_passed_on(
        #[case] screen: u32,
        #[case] rate: u32,
        #[case] expected: usize,
    ) {
        assert!(passed(screen, rate).abs_diff(expected) <= 1);
    }

    #[rstest]
    #[case::a_usual_screen(60)]
    #[case::a_fast_one(144)]
    #[case::one_whose_pictures_come_a_little_late(165)]
    fn nothing_is_given_again_while_new_pictures_come(#[case] screen: u32) {
        let start = Instant::now();
        let mut cadence = Cadence::new(plan(60));
        let mut repeated = 0;
        for number in 0..screen {
            let now = start + Duration::from_secs(1) * number / screen;
            while let Some(again) = cadence.again().filter(|&again| again < now) {
                cadence.repeated(again);
                repeated += 1;
            }
            if cadence.is_due(now) {
                cadence.changed(now);
            }
        }

        assert_eq!(repeated, 0);
    }

    #[test]
    fn a_pause_is_not_made_up_for() {
        let start = Instant::now();
        let mut cadence = Cadence::new(plan(10));
        cadence.changed(start);
        let later = start + Duration::from_secs(3);
        assert!(cadence.is_due(later));
        cadence.changed(later);

        assert!(!cadence.is_due(later + Duration::from_millis(50)));
    }

    #[test]
    fn a_still_picture_is_given_often_at_first_and_then_rarely() {
        let start = Instant::now();
        let mut cadence = Cadence::new(plan(10));
        assert_eq!(cadence.again(), None);
        cadence.changed(start);

        let times: Vec<u128> = (0..8)
            .map(|_| {
                let again = cadence.again().unwrap();
                cadence.repeated(again);
                again.duration_since(start).as_millis()
            })
            .collect();
        assert_eq!(times, [150, 250, 350, 450, 550, 1550, 2550, 3550]);
    }

    #[rstest]
    #[case::as_it_is(None, (1921, 1080), (1920, 1080))]
    #[case::smaller(Some((1280, 720)), (3440, 1440), (1280, 536))]
    #[case::never_larger(Some((1920, 1080)), (800, 601), (800, 600))]
    fn a_picture_fits_into_what_is_wanted(
        #[case] most: Option<(u32, u32)>,
        #[case] whole: (u32, u32),
        #[case] size: (u32, u32),
    ) {
        let plan = Plan {
            most: most.map(|(width, height)| Size::new(width, height)),
            rate: 30,
        };
        assert_eq!(
            plan.size_of(Size::new(whole.0, whole.1)),
            Size::new(size.0, size.1)
        );
    }
}
