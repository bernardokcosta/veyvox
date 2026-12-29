//! Devices of Linux, through the protocol of `PulseAudio`.
//!
//! `PipeWire` speaks it as well, so this works with either and links to no library of the
//! system. Each open device has a connection of its own: nothing waits for anything else.

mod capture;
mod connection;
mod devices;
mod loopback;
mod processes;
mod render;

use pulseaudio::protocol::{
    ChannelMap, Props, ProtocolError, PulseError, SampleFormat, SampleSpec,
};

use crate::{
    Problem,
    loopback::{HearAll, ProcessId},
    microphone::Hear,
    speakers::{Fill, Purpose},
    worker::Stream,
};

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

/// Bytes of a sample.
const BYTES: usize = size_of::<f32>();

/// What an error means for whoever wanted the device.
fn problem(error: &ProtocolError) -> Problem {
    let problem = match error {
        ProtocolError::ServerError(PulseError::AccessDenied | PulseError::AuthKey) => {
            Problem::Denied
        }
        ProtocolError::ServerError(PulseError::Busy) => Problem::Busy,
        ProtocolError::ServerError(PulseError::NoEntity) => Problem::Missing,
        _ => Problem::Failed,
    };
    tracing::debug!(%error, ?problem, "a device failed");
    problem
}

/// Numbers of 32 bits, all channels of a moment after each other.
const fn floats(channels: u8, rate: u32) -> SampleSpec {
    SampleSpec {
        format: SampleFormat::Float32Le,
        channels,
        sample_rate: rate,
    }
}

/// So many hundredths of a second in bytes.
fn pieces(count: usize, spec: SampleSpec) -> u32 {
    let bytes = spec.sample_rate as usize / 100 * usize::from(spec.channels) * BYTES * count;
    u32::try_from(bytes).unwrap_or(u32::MAX)
}

/// How a stream is called in the settings of the system.
fn called(name: &std::ffi::CStr) -> Props {
    let mut props = Props::new();
    props.set(pulseaudio::protocol::Prop::MediaName, name);
    props
}

/// Reads samples of the server into memory that is used again.
fn samples<'a>(bytes: &[u8], into: &'a mut Vec<f32>) -> &'a [f32] {
    into.clear();
    into.extend(
        bytes
            .as_chunks()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes)),
    );
    into
}

/// Two channels that mean left and right.
fn stereo() -> ChannelMap {
    ChannelMap::stereo()
}
