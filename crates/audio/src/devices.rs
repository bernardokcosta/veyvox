//! Which microphones and speakers there are.

use std::time::Duration;

use crate::{Problem, system, worker::Worker};

/// A microphone or speakers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Stays the same when the program or the computer starts again.
    pub id: String,
    /// What the system calls it. Two can have the same name.
    pub name: String,
    /// Whether the system uses it when nothing else is said.
    pub is_default: bool,
}

/// All that can be used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Devices {
    pub microphones: Vec<Device>,
    pub speakers: Vec<Device>,
}

impl Devices {
    /// Asks the system. It opens nothing, but can take some milliseconds.
    ///
    /// # Errors
    ///
    /// If the system does not answer. A computer without devices is no error.
    pub fn list() -> Result<Self, Problem> {
        system::devices()
    }
}

/// How long a system waits after a sign of a change: one headset is several devices, and they
/// come one after another.
pub(crate) const SETTLED: Duration = Duration::from_millis(150);
/// How often to look where the system does not tell of changes.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Tells when devices come, go, get another name, or another one is the default.
#[derive(Debug)]
pub struct Watcher {
    _worker: Worker,
}

impl Watcher {
    /// Calls `changed` with all devices after each change, on a thread of its own, until this
    /// is dropped.
    ///
    /// # Errors
    ///
    /// If there is no thread for it.
    pub fn new(mut changed: impl FnMut(&Devices) + Send + 'static) -> Result<Self, Problem> {
        let mut known = Devices::list().unwrap_or_default();
        let worker = Worker::spawn("audio devices", move |stop| {
            let mut look = || {
                let Ok(now) = Devices::list() else {
                    return;
                };
                if now != known {
                    changed(&now);
                    known = now;
                }
            };
            while !stop.is_wanted() {
                let watched = system::watch(stop, &mut look);
                if let Err(problem) = watched {
                    tracing::debug!(%problem, "changes of devices are not told");
                    stop.pause(LOOK_EVERY);
                    look();
                }
            }
        })?;
        Ok(Self { _worker: worker })
    }
}
