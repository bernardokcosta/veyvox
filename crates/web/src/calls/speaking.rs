//! Who speaks at the moment.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use veyvox_call::engine::EngineNews;
use veyvox_domain::ids::UserId;

use super::news::News;

/// Says it whenever it changes.
pub(super) struct Voices {
    own: Cell<bool>,
    others: RefCell<Vec<UserId>>,
    news: Rc<News>,
}

impl Voices {
    pub(super) fn new(news: Rc<News>) -> Self {
        Self {
            own: Cell::new(false),
            others: RefCell::default(),
            news,
        }
    }

    pub(super) fn set_own(&self, speaks: bool) {
        if self.own.replace(speaks) != speaks {
            self.tell();
        }
    }

    /// `true` if they are others than before.
    pub(super) fn set_others(&self, mut others: Vec<UserId>) -> bool {
        others.sort_unstable();
        others.dedup();
        if *self.others.borrow() == others {
            return false;
        }
        *self.others.borrow_mut() = others;
        self.tell();
        true
    }

    pub(super) fn others_speak(&self) -> bool {
        !self.others.borrow().is_empty()
    }

    fn tell(&self) {
        self.news.tell(EngineNews::Speaking {
            own: self.own.get(),
            others: self.others.borrow().clone(),
        });
    }
}
