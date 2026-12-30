//! How the last starts went, on the disk: whoever fails cannot say so any more.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use veyvox_native::files::Files;
use veyvox_ui::Trouble;

const NAME: &str = "start";
/// So many starts in a row have to fail. One can be somebody who turned the computer off.
const FAILURES: u32 = 2;
/// The app starts again by itself only once in this time. More often would be a loop.
const AGAIN: Duration = Duration::from_mins(5);
/// So many times it is tried again with the graphics card.
const TRIES_WITH_CARD: u32 = 1;

/// What the app was doing when it was last written down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    /// Nothing: it was closed.
    #[default]
    Ended,
    /// It was not there for long.
    Starting,
    Running,
    /// Like `Starting`, for the window that helps.
    Recovering,
}

/// What a start should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// Show the app.
    Usual,
    /// Offer help.
    Recover(Trouble),
    /// Not even the window that helps was there the last time. Only the system can say
    /// something.
    GiveUp,
}

/// Changes how the starts went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Starts {
    phase: Phase,
    /// How many in a row did not come far.
    failed: u32,
    /// How often somebody tried again since it worked.
    tries: u32,
    /// When the app last started again by itself.
    restarted_at_ms: Option<u64>,
}

impl Starts {
    fn begin(&mut self) -> Way {
        if self.phase == Phase::Starting {
            self.failed += 1;
        }
        if self.failed >= FAILURES {
            return Way::Recover(Trouble::NotStarted);
        }
        self.phase = Phase::Starting;
        Way::Usual
    }

    fn begin_recovery(&mut self, trouble: Trouble) -> Way {
        if self.phase == Phase::Recovering {
            self.leave_recovery();
            return Way::GiveUp;
        }
        self.phase = Phase::Recovering;
        Way::Recover(trouble)
    }

    fn settle(&mut self) {
        match self.phase {
            Phase::Starting => {
                *self = Self {
                    phase: Phase::Running,
                    restarted_at_ms: self.restarted_at_ms,
                    ..Self::default()
                };
            }
            Phase::Recovering => self.phase = Phase::Ended,
            Phase::Ended | Phase::Running => {}
        }
    }

    fn end(&mut self) {
        *self = Self {
            restarted_at_ms: self.restarted_at_ms,
            ..Self::default()
        };
    }

    /// The app failed. Says whether it should start again.
    fn fail(&mut self, now_ms: u64) -> bool {
        self.phase = Phase::Ended;
        let is_loop = self.restarted_at_ms.is_some_and(|before| {
            // A clock that was set back says nothing about how long it was.
            Duration::from_millis(before.abs_diff(now_ms)) < AGAIN
        });
        if !is_loop {
            self.restarted_at_ms = Some(now_ms);
        }
        !is_loop
    }

    /// Somebody tries again, and gets back here at once if that fails too.
    fn leave_recovery(&mut self) {
        self.phase = Phase::Ended;
        self.failed = FAILURES - 1;
        self.tries += 1;
    }
}

/// Where that is written down.
#[derive(Clone)]
pub(crate) struct Journal(Files);

impl Journal {
    pub(crate) const fn new(files: Files) -> Self {
        Self(files)
    }

    /// The app starts.
    pub(crate) fn begin(&self) -> Way {
        self.change(Starts::begin)
    }

    /// The window that helps starts.
    pub(crate) fn begin_recovery(&self, trouble: Trouble) -> Way {
        self.change(|starts| starts.begin_recovery(trouble))
    }

    /// It has been there for a while.
    pub(crate) fn settle(&self) {
        self.change(Starts::settle);
    }

    /// Somebody closed the app, and it works.
    pub(crate) fn end(&self) {
        self.change(Starts::end);
    }

    /// The app failed. Says whether it should start again by itself.
    pub(crate) fn fail(&self, now_ms: u64) -> bool {
        self.change(|starts| starts.fail(now_ms))
    }

    /// Somebody tries the app again. Says whether to do that without the graphics card.
    pub(crate) fn leave_recovery(&self) -> bool {
        self.change(|starts| {
            starts.leave_recovery();
            starts.tries > TRIES_WITH_CARD
        })
    }

    /// Whoever comes back from this can fail right after it.
    fn change<T>(&self, change: impl FnOnce(&mut Starts) -> T) -> T {
        let kept = self.0.read(NAME);
        let mut starts: Starts = kept
            .and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default();
        let answer = change(&mut starts);
        match serde_json::to_string(&starts) {
            Ok(text) => self.0.write(NAME, text),
            Err(error) => tracing::error!(%error, "nobody will know how this start went"),
        }
        self.0.finish();
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STALLED: Way = Way::Recover(Trouble::NotStarted);
    const MINUTE: u64 = 60_000;

    #[test]
    fn two_starts_that_fail_lead_to_help() {
        let mut starts = Starts::default();
        assert_eq!(starts.begin(), Way::Usual);
        assert_eq!(starts.begin(), Way::Usual);
        assert_eq!(starts.begin(), STALLED);
    }

    #[test]
    fn a_start_that_works_forgets_the_ones_before() {
        let mut starts = Starts::default();
        starts.begin();
        starts.begin();
        starts.settle();
        assert_eq!(starts.phase, Phase::Running);
        // The computer was turned off meanwhile, twice.
        assert_eq!(starts.begin(), Way::Usual);
        assert_eq!(starts.begin(), Way::Usual);
    }

    #[test]
    fn whoever_closes_the_app_at_once_did_not_fail() {
        let mut starts = Starts::default();
        for _ in 0..5 {
            assert_eq!(starts.begin(), Way::Usual);
            starts.end();
        }
    }

    #[test]
    fn an_app_that_fails_starts_again_once_in_a_while() {
        let mut starts = Starts::default();
        starts.begin();
        starts.settle();
        assert!(starts.fail(100 * MINUTE));
        assert_eq!(starts.begin(), Way::Usual);
        starts.settle();
        assert!(!starts.fail(104 * MINUTE));
        // That one was no new start.
        assert!(starts.fail(105 * MINUTE));
        // Also not if the clock goes back a little.
        assert!(!starts.fail(104 * MINUTE));
    }

    #[test]
    fn whoever_tries_again_gets_back_at_once_and_then_without_the_card() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();
        let journal = Journal::new(files);
        journal.begin();
        journal.begin();
        assert_eq!(journal.begin(), STALLED);

        for is_without_card in [false, true] {
            assert_eq!(journal.begin_recovery(Trouble::NotStarted), STALLED);
            journal.settle();
            assert_eq!(journal.leave_recovery(), is_without_card);
            assert_eq!(journal.begin(), Way::Usual);
            // It fails.
            assert_eq!(journal.begin(), STALLED);
        }

        journal.begin_recovery(Trouble::NotStarted);
        journal.leave_recovery();
        journal.begin();
        journal.settle();
        journal.begin_recovery(Trouble::Crashed);
        assert!(!journal.leave_recovery());
    }

    #[test]
    fn it_gives_up_when_there_is_no_help_either() {
        let mut starts = Starts::default();
        let crashed = Way::Recover(Trouble::Crashed);
        assert_eq!(starts.begin_recovery(Trouble::Crashed), crashed);
        assert_eq!(starts.begin_recovery(Trouble::Crashed), Way::GiveUp);
        // And then the app gets another chance.
        assert_eq!(starts.begin(), Way::Usual);
    }

    #[test]
    fn a_damaged_journal_is_a_new_one() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("start.json"), "{\"phase\":7").unwrap();
        let files = Files::open(folder.path()).unwrap();

        assert_eq!(Journal::new(files).begin(), Way::Usual);
    }
}
