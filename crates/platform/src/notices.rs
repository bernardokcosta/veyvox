//! Notices of the system.
//!
//! Somebody can click one much later, from the list that the system keeps, so what it is
//! about is kept for as long. Not forever: a system does not always tell when one is gone.

use std::{collections::VecDeque, path::Path, sync::Arc};

use parking_lot::Mutex;

use crate::identity::Identity;

/// How many that nobody clicked are kept.
const MOST: usize = 100;

/// Whether the system shows notices of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// There is nothing that would show them.
    Missing,
    /// Somebody turned them off in the settings of the system.
    Blocked,
    /// It shows them.
    Ready,
}

/// A line for whoever does not look at the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The first line.
    pub title: String,
    /// The rest.
    pub text: String,
}

/// Which notice.
pub(crate) type Number = u64;

/// Something that happened to a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    Clicked,
    /// Nobody can click it any more.
    Gone,
}

/// What hears about it, from any thread.
pub(crate) type Hear = Arc<dyn Fn(Number, Fate) + Send + Sync>;

/// Shows notices, and remembers what each `T` is about.
pub struct Notices<T> {
    kept: Arc<Mutex<Kept<T>>>,
    shown: crate::system::notices::Shown,
}

impl<T: Send + 'static> Notices<T> {
    /// `clicked` is called from any thread and must not wait. `icon` is a picture for
    /// systems that do not know the one of the app. Needs a tokio runtime.
    pub fn new(
        identity: &Identity,
        icon: &Path,
        clicked: impl Fn(T) + Send + Sync + 'static,
    ) -> Self {
        let kept = Arc::new(Mutex::new(Kept::default()));
        let hear: Hear = {
            let kept = Arc::clone(&kept);
            Arc::new(move |number, fate| {
                let about = kept.lock().take(number);
                if let (Some(about), Fate::Clicked) = (about, fate) {
                    clicked(about);
                }
            })
        };
        Self {
            kept,
            shown: crate::system::notices::Shown::new(identity, icon, hear),
        }
    }

    /// Whether it shows any now. That can change at any time.
    #[must_use]
    pub fn permission(&self) -> Permission {
        self.shown.permission()
    }

    /// Shows one. Whether anybody sees it is up to the system.
    pub fn show(&self, notice: &Notice, about: T) {
        let (number, oldest) = self.kept.lock().add(about);
        if let Some(oldest) = oldest {
            self.shown.forget(oldest);
        }
        self.shown.show(number, notice);
    }
}

struct Kept<T> {
    /// The oldest first.
    all: VecDeque<(Number, T)>,
    last: Number,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            all: VecDeque::new(),
            last: 0,
        }
    }
}

impl<T> Kept<T> {
    /// Returns its number, and the one that is not kept any more for it.
    fn add(&mut self, about: T) -> (Number, Option<Number>) {
        self.last += 1;
        self.all.push_back((self.last, about));
        let oldest = (self.all.len() > MOST).then(|| self.all.pop_front());
        (self.last, oldest.flatten().map(|(number, _)| number))
    }

    fn take(&mut self, number: Number) -> Option<T> {
        let at = self.all.iter().position(|(other, _)| *other == number)?;
        self.all.remove(at).map(|(_, about)| about)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_notice_is_about_is_kept_until_it_is_taken() {
        let mut kept = Kept::default();
        let (first, _) = kept.add("a");
        let (second, _) = kept.add("b");

        assert_eq!(kept.take(second), Some("b"));
        assert_eq!(kept.take(second), None);
        assert_eq!(kept.take(first), Some("a"));
    }

    #[test]
    fn the_oldest_is_forgotten_when_there_are_too_many() {
        let mut kept = Kept::default();
        let (first, _) = kept.add(0);
        for about in 1..MOST {
            assert_eq!(kept.add(about).1, None);
        }

        assert_eq!(kept.add(MOST).1, Some(first));
        assert_eq!(kept.take(first), None);
        assert_eq!(kept.all.len(), MOST);
    }
}
