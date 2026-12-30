//! What the rules of the call are told.

use veyvox_call::engine::{CaptureNews, EngineNews};

use crate::queue::Queue;

pub(super) type News = Queue<EngineNews>;

impl News {
    pub(super) fn capture(&self, news: CaptureNews) {
        self.tell(EngineNews::Capture(news));
    }
}
