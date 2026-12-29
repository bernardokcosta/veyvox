//! Devices of macOS, through the hardware layer of Core Audio.
//!
//! The layer above it follows another default only for speakers, and libraries that use both
//! link to functions of macOS 14: a program with them does not start before that.

mod capture;
mod device;
mod devices;
mod loopback;
mod object;
mod permission;
mod render;
mod tap;

use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use objc2_core_audio::{
    kAudioDevicePermissionsError, kAudioHardwareBadDeviceError, kAudioHardwareBadObjectError,
};

use crate::{
    Problem,
    loopback::{HearAll, ProcessId},
    microphone::Hear,
    speakers::{Fill, Purpose},
    worker::{Ending, Stop, Stream, Waking},
};
use object::Refused;

pub(crate) use devices::{devices, watch};

pub(crate) fn microphone(device: Option<String>, hear: Hear) -> impl Stream {
    capture::Capture::new(device, hear)
}

/// It makes no difference here what they are for.
pub(crate) fn speakers(device: Option<String>, _: Purpose, fill: Fill) -> impl Stream {
    render::Render::new(device, fill)
}

pub(crate) fn loopback(without: ProcessId, hear: HearAll) -> impl Stream {
    loopback::Everything::new(without, hear)
}

/// What an error means for whoever wanted the device.
fn problem(error: Refused) -> Problem {
    #[expect(non_upper_case_globals, reason = "names of Core Audio")]
    let problem = match error.0 {
        kAudioHardwareBadDeviceError | kAudioHardwareBadObjectError => Problem::Missing,
        kAudioDevicePermissionsError => Problem::Busy,
        _ => Problem::Failed,
    };
    tracing::debug!(%error, ?problem, "a device failed");
    problem
}

/// How often to look at what Core Audio does not tell.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// What the thread of a device is woken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Stop,
    /// Another default, or another format.
    Changed,
    Gone,
}

/// Where signs come from and go to.
struct Signs {
    tell: Sender<Sign>,
    told: Receiver<Sign>,
}

impl Signs {
    fn new() -> Self {
        let (tell, told) = channel();
        Self { tell, told }
    }

    /// Gives a sign each time it is called.
    fn teller(&self, sign: Sign) -> impl Fn() + Send + Sync + 'static {
        let tell = self.tell.clone();
        move || {
            // Nobody listens any more once the device is closed.
            let _ = tell.send(sign);
        }
    }

    fn until<'a>(&self, stop: &'a Stop) -> Waking<'a> {
        stop.waking(self.teller(Sign::Stop))
    }

    /// Waits until a sign ends it, or what `look` finds.
    fn wait(&self, look: &mut dyn FnMut() -> Option<Ending>) -> Ending {
        loop {
            match self.told.recv_timeout(LOOK_EVERY) {
                Ok(Sign::Stop) => return Ending::Stopped,
                Ok(Sign::Changed) => return Ending::Changed,
                Ok(Sign::Gone) => return Ending::Lost(Problem::Missing),
                Err(_) => {
                    if let Some(ending) = look() {
                        return ending;
                    }
                }
            }
        }
    }
}
