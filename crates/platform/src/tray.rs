//! The icon beside the clock, with its menu.

use std::{collections::BTreeMap, sync::Arc};

use parking_lot::Mutex;

use crate::identity::Identity;

/// A line of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item<A> {
    /// Something to choose.
    Action {
        /// What it does.
        action: A,
        /// What people read.
        label: String,
        /// Whether it can be chosen now.
        is_enabled: bool,
    },
    /// A line between two groups.
    Separator,
}

/// What somebody did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Used<A> {
    /// Clicked the icon.
    Icon,
    /// Chose something from the menu.
    Item(A),
}

/// A line of the menu, as the systems get it. The number is never used again, so that a
/// menu that was changed while it was open leads to nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    Action {
        number: i32,
        label: String,
        is_enabled: bool,
    },
    Separator {
        number: i32,
    },
}

/// The number of what was chosen, or nothing for the icon. From any thread.
pub(crate) type Hear = Arc<dyn Fn(Option<i32>) + Send + Sync>;

/// The icon. It is gone when this is dropped.
pub struct Tray<A> {
    numbered: Arc<Mutex<Numbered<A>>>,
    shown: crate::system::tray::Shown,
}

impl<A: Copy + Send + 'static> Tray<A> {
    /// `used` is called from any thread and must not wait. Only on the main thread, and in
    /// a tokio runtime. `None` if the system has no place for it.
    pub fn new(
        identity: &Identity,
        items: Vec<Item<A>>,
        used: impl Fn(Used<A>) + Send + Sync + 'static,
    ) -> Option<Self> {
        let mut numbered = Numbered::default();
        let lines = numbered.number(items);
        let numbered = Arc::new(Mutex::new(numbered));
        let hear: Hear = {
            let numbered = Arc::clone(&numbered);
            Arc::new(move |number| {
                let what = match number {
                    None => Some(Used::Icon),
                    Some(number) => numbered
                        .lock()
                        .actions
                        .get(&number)
                        .copied()
                        .map(Used::Item),
                };
                if let Some(what) = what {
                    used(what);
                }
            })
        };
        let shown = crate::system::tray::Shown::new(identity, lines, hear)
            .inspect_err(|error| tracing::warn!(%error, "there is no place for an icon"))
            .ok()?;
        Some(Self { numbered, shown })
    }

    /// Changes the menu.
    pub fn set(&mut self, items: Vec<Item<A>>) {
        let lines = self.numbered.lock().number(items);
        self.shown.set(lines);
    }
}

struct Numbered<A> {
    actions: BTreeMap<i32, A>,
    last: i32,
}

impl<A> Default for Numbered<A> {
    fn default() -> Self {
        Self {
            actions: BTreeMap::new(),
            last: 0,
        }
    }
}

impl<A> Numbered<A> {
    fn number(&mut self, items: Vec<Item<A>>) -> Vec<Line> {
        self.actions.clear();
        items
            .into_iter()
            .map(|item| {
                self.last += 1;
                let number = self.last;
                match item {
                    Item::Action {
                        action,
                        label,
                        is_enabled,
                    } => {
                        self.actions.insert(number, action);
                        Line::Action {
                            number,
                            label,
                            is_enabled,
                        }
                    }
                    Item::Separator => Line::Separator { number },
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_of_an_older_menu_means_nothing() {
        let item = |action| Item::Action {
            action,
            label: String::new(),
            is_enabled: true,
        };
        let mut numbered = Numbered::default();

        let first = numbered.number(vec![item('a'), Item::Separator, item('b')]);
        assert!(matches!(first[1], Line::Separator { number: 2 }));
        assert_eq!(numbered.actions, BTreeMap::from([(1, 'a'), (3, 'b')]));
        numbered.number(vec![item('b')]);

        assert_eq!(numbered.actions, BTreeMap::from([(4, 'b')]));
    }
}
