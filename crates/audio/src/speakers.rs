use std::time::Duration;

use crate::{Problem, StereoPiece, system, worker::Worker};

/// What is known about a piece that is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Played {
    /// How long it takes until its first sample is heard.
    pub latency: Duration,
}

/// What somebody hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Other people. Nothing is as important, and it has to be soon.
    Call,
    /// Something that nobody answers.
    Film,
}

/// Where the pieces of speakers come from.
pub(crate) type Fill = Box<dyn FnMut(&mut StereoPiece, Played) + Send>;

/// Open speakers. Dropping them closes the device before that returns.
#[derive(Debug)]
pub struct Speakers {
    _worker: Worker,
}

impl Speakers {
    /// Opens speakers and asks `fill` for each piece shortly before it is needed, on a thread
    /// of its own. A piece is silent until something is written to it. One that comes too
    /// late is a gap and nothing more.
    ///
    /// Another default device, and one that goes, are dealt with as in
    /// [`Microphone::open`](crate::Microphone::open).
    ///
    /// # Errors
    ///
    /// If they cannot be opened. `ended` is not called then.
    pub fn open(
        device: Option<&str>,
        purpose: Purpose,
        fill: impl FnMut(&mut StereoPiece, Played) + Send + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let stream = system::speakers(device.map(Into::into), purpose, Box::new(fill));
        let worker = Worker::open("speakers", stream, ended)?;
        Ok(Self { _worker: worker })
    }
}
