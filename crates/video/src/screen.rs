//! Screens and windows.

use std::{sync::Arc, time::Instant};

use crate::{Picture, Plan, Problem, Size, system, worker::Worker};

/// Who picks what is captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    /// Somebody picks one of [`sources`] in the app.
    App,
    /// The system asks by itself when a capture begins, and says nothing about what there is.
    System,
}

/// Whether a capture can bring bright colours into the usual range.
pub const MAKES_SDR: bool = cfg!(windows);

/// Who picks on this computer. It stays the same while the app runs.
#[must_use]
pub fn picks_source() -> Picker {
    system::picks_source()
}

/// What a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum SourceKind {
    Screen,
    Window,
}

/// A small picture to show what a source is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// How large.
    pub size: Size,
    /// Red, green, blue and how solid it is, of each pixel, from the top.
    pub rgba: Vec<u8>,
}

/// Something that can be captured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Which one. Only until it is closed.
    pub id: String,
    /// What it is called: the title of a window, nothing for a screen.
    pub name: String,
    /// Whether it is a screen or a window.
    pub kind: SourceKind,
    /// What is on it at the moment.
    pub thumbnail: Option<Image>,
    /// What its program looks like.
    pub icon: Option<Image>,
}

/// Everything that can be captured, the screens first. Looks at all of it, which takes a
/// moment. Nothing where the system picks.
///
/// # Errors
///
/// If the system does not tell.
pub fn sources() -> Result<Vec<Source>, Problem> {
    system::sources()
}

/// What is captured, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenSetup {
    /// Which source. `None` where the system picks: [`Screen::open`] waits for the answer then.
    pub source: Option<String>,
    /// How large and how often.
    pub plan: Plan,
    /// Brings the bright colours of a screen with a high range into the usual one, instead of
    /// leaving it to the system.
    pub is_sdr: bool,
}

/// Gets what is captured: a picture and when it was taken. Called from the thread of the
/// capture, which has nothing to do but wait for the next one.
pub(crate) type See = Box<dyn FnMut(Arc<dyn Picture>, Instant) + Send>;

/// A screen or window that is captured. It is not any more when this is dropped.
#[derive(Debug)]
pub struct Screen(Worker);

impl Screen {
    /// Begins, and returns with the first picture. A picture that does not change is given
    /// again from time to time. If it ends by itself, `ended` learns why.
    ///
    /// # Errors
    ///
    /// If it cannot be captured. `ended` is not called then.
    pub fn open(
        setup: ScreenSetup,
        see: impl FnMut(Arc<dyn Picture>, Instant) + Send + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let plan = setup.plan;
        let see: See = Box::new(see);
        Worker::open("screen", plan, ended, move |work, opened| {
            system::capture_screen(&setup, work, opened, see)
        })
        .map(Self)
    }

    /// Makes the next pictures of another size, or more or fewer of them.
    pub fn set(&self, plan: Plan) {
        self.0.set(plan);
    }
}
