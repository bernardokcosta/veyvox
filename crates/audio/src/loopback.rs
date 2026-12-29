use crate::{Problem, StereoPiece, system, worker::Worker};

/// A running program, by the number the system gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessId(pub u32);

impl ProcessId {
    /// This program.
    #[must_use]
    pub fn own() -> Self {
        Self(std::process::id())
    }
}

/// Where the pieces of what the computer plays go.
pub(crate) type HearAll = Box<dyn FnMut(&StereoPiece) + Send>;

/// Hears what the computer plays. Dropping it ends that before it returns.
#[derive(Debug)]
pub struct Loopback {
    _worker: Worker,
}

impl Loopback {
    /// Gives `hear` a piece of what the computer plays every 10 ms, on a thread of its own,
    /// silence too. A program and all it started are left out: a call must not hear itself.
    ///
    /// # Errors
    ///
    /// [`Problem::Unsupported`] if the system can only give everything, with the program.
    pub fn open(
        without: ProcessId,
        hear: impl FnMut(&StereoPiece) + Send + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let stream = system::loopback(without, Box::new(hear));
        let worker = Worker::open("loopback", stream, ended)?;
        Ok(Self { _worker: worker })
    }
}
