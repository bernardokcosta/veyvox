//! The newest picture of a capture, between the thread of the system and that of the capture.

use std::sync::Arc;

use objc2_core_media::CMSampleBuffer;
use parking_lot::Mutex;

use super::picture::BufferPicture;
use crate::{Problem, worker::Work};

/// One place: a picture that nobody took is not worth keeping when there is another.
pub(super) struct Newest {
    picture: Mutex<Option<Arc<BufferPicture>>>,
    /// Why there will be no more.
    end: Mutex<Option<Problem>>,
    work: Arc<Work>,
}

impl Newest {
    pub(super) fn new(work: &Arc<Work>) -> Arc<Self> {
        Arc::new(Self {
            picture: Mutex::new(None),
            end: Mutex::new(None),
            work: Arc::clone(work),
        })
    }

    /// Keeps what the system gives. Not all of it has a picture: some only say that nothing
    /// changed.
    pub(super) fn put(&self, sample: &CMSampleBuffer) {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: it only looks at the sample, which the caller has.
        let buffer = unsafe { sample.image_buffer() };
        if let Some(buffer) = buffer {
            let picture = Arc::new(BufferPicture::new(buffer));
            // The one before goes only when nobody waits for the lock.
            let before = self.picture.lock().replace(picture);
            drop(before);
            self.work.has_picture();
        }
    }

    pub(super) fn take(&self) -> Option<Arc<BufferPicture>> {
        self.picture.lock().take()
    }

    /// There will be no more.
    pub(super) fn end(&self, problem: Problem) {
        *self.end.lock() = Some(problem);
        self.work.has_closed();
    }

    /// Why, if the system said so.
    pub(super) fn problem(&self) -> Option<Problem> {
        *self.end.lock()
    }
}
