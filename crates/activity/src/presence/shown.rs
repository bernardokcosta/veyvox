//! Which of the programs that tell something is shown.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
};

use parking_lot::Mutex;
use tokio::sync::watch;

use super::told::Told;

/// What a program told last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Push {
    /// The id the program has at Discord.
    pub(crate) client: String,
    /// The process it says it is. Nobody checks that: one from inside of a container has
    /// another number outside.
    pub(crate) process: Option<u32>,
    pub(crate) told: Told,
}

#[cfg(test)]
impl Push {
    pub(crate) fn test(client: &str, activity: &serde_json::Value) -> Self {
        Self {
            client: client.to_owned(),
            process: None,
            told: Told::read(activity.as_object().expect("an object")),
        }
    }
}

/// What all programs told. The last to tell something is shown.
pub(super) struct Pushes {
    /// By connection, with a number that grows with each.
    all: Mutex<HashMap<u64, (u64, Push)>>,
    last: AtomicU64,
    shown: watch::Sender<Option<Push>>,
}

impl Pushes {
    pub(super) fn new(shown: watch::Sender<Option<Push>>) -> Self {
        Self {
            all: Mutex::default(),
            last: AtomicU64::new(0),
            shown,
        }
    }

    /// A number nothing else has.
    pub(super) fn number(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed)
    }

    /// What a connection tells now, or that it tells nothing any more.
    pub(super) fn set(&self, connection: u64, push: Option<Push>) {
        let mut all = self.all.lock();
        match push {
            Some(push) => drop(all.insert(connection, (self.number(), push))),
            None => drop(all.remove(&connection)),
        }

        let last = all.values().max_by_key(|(number, _)| *number);
        let last = last.map(|(_, push)| push);
        self.shown.send_if_modified(|shown| {
            let is_new = shown.as_ref() != last;
            if is_new {
                *shown = last.cloned();
            }
            is_new
        });
    }

    pub(super) fn has(&self, connection: u64) -> bool {
        self.all.lock().contains_key(&connection)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn push(name: &str) -> Push {
        Push::test("1", &json!({"name": name}))
    }

    #[test]
    fn the_last_to_tell_something_is_shown() {
        let (shown, mut seen) = watch::channel(None);
        let pushes = Pushes::new(shown);
        let mut now = || {
            let changed = seen.has_changed().expect("a sender");
            let push = seen.borrow_and_update().clone();
            (changed, push.and_then(|push| push.told.name))
        };
        let name = |name: &str| Some(name.to_owned());

        pushes.set(1, Some(push("A")));
        assert_eq!(now(), (true, name("A")));
        pushes.set(2, Some(push("B")));
        assert_eq!(now(), (true, name("B")));
        pushes.set(2, Some(push("B")));
        assert_eq!(now(), (false, name("B")), "the same again");
        pushes.set(1, Some(push("A")));
        assert_eq!(now(), (true, name("A")));
        pushes.set(1, None);
        assert_eq!(now(), (true, name("B")), "the other is still there");
        pushes.set(2, None);
        assert_eq!(now(), (true, None));
    }
}
