//! Microphones.

use std::time::{Duration, Instant, SystemTime};

use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    Command, CreateRecordStreamReply, LatencyParams, ProtocolError, RecordLatency,
    RecordStreamParams, ServerInfo, SubscriptionMask,
};

use super::{
    called,
    connection::{Connection, Message},
    devices::microphone,
    floats, pieces, problem, samples,
};
use crate::{
    PIECE, Problem,
    intake::{Intake, length},
    microphone::{Hear, Heard},
    worker::{Ending, Stop, Stream},
};

/// How often to ask how late the sound is. It changes with the device, and slowly.
const ASK_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Capture {
    device: Option<String>,
    hear: Hear,
}

impl Capture {
    pub(super) fn new(device: Option<String>, hear: Hear) -> Self {
        Self { device, hear }
    }

    fn work(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, ProtocolError> {
        let mut server = Connection::open()?;
        let _waking = server.until(stop)?;
        server.subscribe(SubscriptionMask::SERVER)?;
        let default = default_source(&mut server)?;
        let source = microphone(&mut server, self.device.as_deref())?;
        // As the device has it: the server would mix channels and rates less well.
        let spec = floats(source.sample_spec.channels, source.sample_spec.sample_rate);
        let stream: CreateRecordStreamReply =
            server.ask(&Command::CreateRecordStream(RecordStreamParams {
                sample_spec: spec,
                channel_map: source.channel_map,
                // The server follows its default only if nothing else was said.
                source_name: self.device.is_some().then_some(source.name),
                buffer_attr: BufferAttr {
                    fragment_size: pieces(1, spec),
                    ..Default::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    no_move: self.device.is_some(),
                    ..Default::default()
                },
                props: called(c"Microphone"),
                ..Default::default()
            }))?;
        opened();

        let mut intake = Intake::<PIECE>::new(spec.channels.into(), spec.sample_rate);
        let mut heard = Vec::new();
        let mut late = Duration::ZERO;
        let mut asked: Option<Instant> = None;
        while !stop.is_wanted() {
            if asked.is_none_or(|asked| asked.elapsed() >= ASK_EVERY) {
                let latency: RecordLatency =
                    server.ask(&Command::GetRecordLatency(LatencyParams {
                        channel: stream.channel,
                        now: SystemTime::now(),
                    }))?;
                late = Duration::from_micros(latency.source_usec);
                asked = Some(Instant::now());
            }

            match server.next(ASK_EVERY)? {
                Some(Message::Sound { bytes, .. }) => {
                    let samples = samples(bytes, &mut heard);
                    let frames = samples.len() / usize::from(spec.channels);
                    let age = late + length(frames, spec.sample_rate);
                    intake.push(samples, age, &mut |piece, latency| {
                        (self.hear)(piece, Heard { latency });
                    });
                }
                Some(Message::Killed(_)) => {
                    return Ok(Ending::Lost(Problem::Missing));
                }
                Some(Message::Changed(_)) if self.device.is_none() => {
                    let now = default_source(&mut server)?;
                    if now != default {
                        return Ok(Ending::Changed);
                    }
                }
                _ => {}
            }
        }
        Ok(Ending::Stopped)
    }
}

impl Stream for Capture {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(&error)))
    }
}

fn default_source(server: &mut Connection) -> Result<Option<std::ffi::CString>, ProtocolError> {
    let info: ServerInfo = server.ask(&Command::GetServerInfo)?;
    Ok(info.default_source_name)
}
