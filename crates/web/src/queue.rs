//! What one part of the page tells another that has no time at the moment.

use std::{cell::RefCell, collections::VecDeque};

use tokio::sync::Notify;

/// More than this waits only while the page stands still. What only shows how something is at
/// the moment is left out then.
const MANY: usize = 64;

/// What was said and nobody heard yet.
pub(crate) struct Queue<T> {
    waiting: RefCell<VecDeque<T>>,
    came: Notify,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            waiting: RefCell::default(),
            came: Notify::new(),
        }
    }
}

impl<T> Queue<T> {
    pub(crate) fn tell(&self, news: T) {
        self.waiting.borrow_mut().push_back(news);
        self.came.notify_one();
    }

    /// The same for what comes again soon.
    pub(crate) fn mention(&self, news: T) {
        if self.waiting.borrow().len() < MANY {
            self.tell(news);
        }
    }

    pub(crate) async fn next(&self) -> T {
        loop {
            let news = self.waiting.borrow_mut().pop_front();
            if let Some(news) = news {
                return news;
            }
            self.came.notified().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_was_said_is_heard_in_order() {
        let queue = Queue::default();
        queue.tell(1);
        queue.mention(2);

        assert_eq!((queue.next().await, queue.next().await), (1, 2));
    }

    #[test]
    fn what_comes_again_is_left_out_when_nobody_hears() {
        let queue = Queue::default();
        for number in 0..=MANY {
            queue.mention(number);
        }
        queue.tell(1_000);

        let waiting = queue.waiting.borrow();
        assert_eq!(waiting.len(), MANY + 1);
        assert_eq!(waiting.back(), Some(&1_000));
    }
}
