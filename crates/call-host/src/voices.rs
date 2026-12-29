//! Who speaks.

use std::collections::BTreeSet;

use parking_lot::Mutex;
use veyvox_call::engine::EngineNews;
use veyvox_domain::ids::UserId;

use crate::news::News;

#[derive(Default)]
struct Speaking {
    own: bool,
    others: BTreeSet<UserId>,
}

/// Knows who speaks, and says so when it changes.
pub(crate) struct Voices {
    speaking: Mutex<Speaking>,
    news: News,
}

impl Voices {
    pub(crate) fn new(news: News) -> Self {
        Self {
            speaking: Mutex::default(),
            news,
        }
    }

    pub(crate) fn set_own(&self, speaks: bool) {
        self.change(|speaking| std::mem::replace(&mut speaking.own, speaks) != speaks);
    }

    pub(crate) fn set(&self, user_id: UserId, speaks: bool) {
        self.change(|speaking| {
            if speaks {
                speaking.others.insert(user_id)
            } else {
                speaking.others.remove(&user_id)
            }
        });
    }

    /// Whether anybody else does.
    pub(crate) fn others_speak(&self) -> bool {
        !self.speaking.lock().others.is_empty()
    }

    fn change(&self, change: impl FnOnce(&mut Speaking) -> bool) {
        let mut speaking = self.speaking.lock();
        if change(&mut speaking) {
            // Still locked, so that nothing older is said later.
            self.news.tell(EngineNews::Speaking {
                own: speaking.own,
                others: speaking.others.iter().copied().collect(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    #[test]
    fn only_changes_are_told() {
        let (tell, mut told) = mpsc::channel(8);
        let voices = Voices::new(News::new(tell));
        let bob = UserId::new(2);

        voices.set_own(false);
        voices.set(bob, true);
        voices.set(bob, true);
        assert!(voices.others_speak());
        voices.set_own(true);
        voices.set(bob, false);
        assert!(!voices.others_speak());

        let mut all = Vec::new();
        while let Ok(EngineNews::Speaking { own, others }) = told.try_recv() {
            all.push((own, others));
        }
        assert_eq!(
            all,
            [(false, vec![bob]), (true, vec![bob]), (true, Vec::new())]
        );
    }
}
