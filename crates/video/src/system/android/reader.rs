//! What a camera or the screen draws on, and Rust reads.

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use ndk::{
    hardware_buffer::HardwareBufferUsage,
    media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader},
    media_error::MediaError,
    native_window::NativeWindow,
};
use veyvox_java::{Question, Ticket, Told, bridge};

use crate::{Problem, Size, worker::Work};

/// One is read while the next ones are drawn.
const PICTURES: i32 = 3;

/// Reads pictures. `work` learns of each new one.
pub(super) struct Reader(ImageReader);

impl Reader {
    pub(super) fn new(size: Size, format: ImageFormat, work: &Arc<Work>) -> Result<Self, Problem> {
        let pixels = |side: u32| i32::try_from(side).unwrap_or(i32::MAX);
        let mut reader = ImageReader::new_with_usage(
            pixels(size.width),
            pixels(size.height),
            format,
            HardwareBufferUsage::CPU_READ_OFTEN,
            PICTURES,
        )
        .map_err(failed)?;
        let work = Arc::clone(work);
        reader
            .set_image_listener(Box::new(move |_| work.has_picture()))
            .map_err(failed)?;
        Ok(Self(reader))
    }

    /// What Java gives to who draws.
    pub(super) fn canvas(&self) -> Result<NativeWindow, Problem> {
        self.0.window().map_err(failed)
    }

    /// The newest picture, if there is one that was not read yet.
    pub(super) fn newest(&self) -> Result<Option<Image>, Problem> {
        match self.0.acquire_latest_image().map_err(failed)? {
            AcquireResult::Image(image) => Ok(Some(image)),
            AcquireResult::NoBufferAvailable | AcquireResult::MaxImagesAcquired => Ok(None),
        }
    }
}

pub(super) fn failed(error: MediaError) -> Problem {
    tracing::warn!(%error, "pictures cannot be read");
    Problem::Failed
}

/// Something that Java opened. It is closed when this is dropped.
pub(super) struct Opened(pub(super) Ticket);

impl Opened {
    /// A number for something that is to be opened.
    pub(super) fn next() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        Self(Ticket(LAST.fetch_add(1, Ordering::Relaxed)))
    }

    /// Ends the work when Java loses it.
    pub(super) fn follow(&self, work: &Arc<Work>) -> bridge::Listening {
        let (own, work) = (self.0, Arc::clone(work));
        bridge::listen(move |told| {
            if matches!(told, Told::Lost { ticket } if *ticket == own) {
                work.has_closed();
            }
        })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        bridge::order(&Question::Close { ticket: self.0 });
    }
}
