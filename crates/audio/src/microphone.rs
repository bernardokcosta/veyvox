use std::time::Duration;

use crate::{MonoPiece, Problem, system, worker::Worker};

/// What is known about a piece of a microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// How long ago its first sample was at the microphone.
    pub latency: Duration,
}

/// Where the pieces of a microphone go.
pub(crate) type Hear = Box<dyn FnMut(&mut MonoPiece, Heard) + Send>;

/// An open microphone. Dropping it closes the device before that returns.
#[derive(Debug)]
pub struct Microphone {
    _worker: Worker,
}

impl Microphone {
    /// Opens a microphone and gives `hear` a piece every 10 ms, on a thread of its own.
    ///
    /// Without a device it is the one of the system, and another one as soon as the system
    /// has another default: nothing has to be done, only a few pieces are missing. The same
    /// happens when a device gets another format. A device that is gone for more than a second
    /// ends it, and so does the default one if there is no other: `ended` learns why.
    ///
    /// # Errors
    ///
    /// If it cannot be opened. `ended` is not called then. On macOS the person may still be
    /// asked: until then it hears silence, and [`Problem::Denied`] ends it.
    pub fn open(
        device: Option<&str>,
        hear: impl FnMut(&mut MonoPiece, Heard) + Send + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let stream = system::microphone(device.map(Into::into), Box::new(hear));
        let worker = Worker::open("microphone", stream, ended)?;
        Ok(Self { _worker: worker })
    }
}
