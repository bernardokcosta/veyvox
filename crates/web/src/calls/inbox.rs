//! What a device should do next.

use std::cell::{Cell, RefCell};

use tokio::sync::Notify;

/// Holds the newest wish. What came while the device was opened is skipped but for the last.
pub(super) struct Inbox<T> {
    last: RefCell<T>,
    is_new: Cell<bool>,
    came: Notify,
}

impl<T: Clone + Default> Inbox<T> {
    pub(super) fn new() -> Self {
        Self {
            last: RefCell::default(),
            is_new: Cell::new(false),
            came: Notify::new(),
        }
    }

    pub(super) fn put(&self, wanted: T) {
        *self.last.borrow_mut() = wanted;
        self.again();
    }

    /// Lets the device look once more at what it should do.
    pub(super) fn again(&self) {
        self.is_new.set(true);
        self.came.notify_one();
    }

    pub(super) async fn next(&self) -> T {
        while !self.is_new.replace(false) {
            self.came.notified().await;
        }
        self.last.borrow().clone()
    }
}
