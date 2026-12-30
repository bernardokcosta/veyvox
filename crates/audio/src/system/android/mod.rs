//! Devices of Android, through `AAudio`. Which there are, and which one a call goes to, only
//! Java knows.

mod capture;
mod devices;
mod render;
mod stream;

use crate::{
    Problem,
    loopback::{HearAll, ProcessId},
    microphone::Hear,
    speakers::{Fill, Purpose},
    worker::{Ending, Stop, Stream},
};

pub(crate) use devices::{devices, watch};

pub(crate) fn microphone(device: Option<String>, hear: Hear) -> impl Stream {
    capture::Capture::new(device, hear)
}

pub(crate) fn speakers(device: Option<String>, purpose: Purpose, fill: Fill) -> impl Stream {
    render::Render::new(device, purpose, fill)
}

/// What a phone plays belongs to other apps, and those say who may hear it.
pub(crate) fn loopback(_without: ProcessId, _hear: HearAll) -> impl Stream {
    Nothing
}

struct Nothing;

impl Stream for Nothing {
    fn run(&mut self, _stop: &Stop, _opened: &mut dyn FnMut()) -> Ending {
        Ending::Lost(Problem::Unsupported)
    }
}
