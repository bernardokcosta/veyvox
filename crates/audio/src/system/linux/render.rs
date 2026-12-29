//! Speakers.

use std::{
    ffi::CString,
    time::{Duration, Instant, SystemTime},
};

use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    Command, CreatePlaybackStreamReply, LatencyParams, PlaybackLatency, PlaybackStreamParams,
    ProtocolError, ServerInfo, SubscriptionMask,
};

use super::{
    BYTES, called,
    connection::{Connection, Message},
    devices::speakers,
    floats, pieces, problem, stereo,
};
use crate::{
    Problem,
    intake::length,
    outlet::Outlet,
    speakers::{Fill, Played},
    worker::{Ending, Stop, Stream},
};

const CHANNELS: u8 = 2;
/// Bytes of both channels.
const FRAME: usize = CHANNELS as usize * BYTES;
/// How much waits in the server, in pieces. Its thread is preferred to others and the one
/// here is not, so this is more than on other systems.
const WAITING: usize = 3;
/// See `capture`.
const ASK_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Render {
    device: Option<String>,
    fill: Fill,
}

impl Render {
    pub(super) fn new(device: Option<String>, fill: Fill) -> Self {
        Self { device, fill }
    }

    fn work(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, ProtocolError> {
        let mut server = Connection::open()?;
        let _waking = server.until(stop)?;
        server.subscribe(SubscriptionMask::SERVER)?;
        let default = default_sink(&mut server)?;
        let sink = speakers(&mut server, self.device.as_deref())?;
        // At the rate of the device: the server would make it less well.
        let spec = floats(CHANNELS, sink.sample_spec.sample_rate);
        let stream: CreatePlaybackStreamReply =
            server.ask(&Command::CreatePlaybackStream(PlaybackStreamParams {
                sample_spec: spec,
                channel_map: stereo(),
                // The server follows its default only if nothing else was said.
                sink_name: self.device.is_some().then_some(sink.name),
                buffer_attr: BufferAttr {
                    target_length: pieces(WAITING, spec),
                    // It plays from the beginning, and goes on after a gap.
                    pre_buffering: 0,
                    minimum_request_length: pieces(1, spec),
                    ..Default::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    no_move: self.device.is_some(),
                    ..Default::default()
                },
                props: called(c"Voices"),
                ..Default::default()
            }))?;

        let mut queue = Queue {
            channel: stream.channel,
            rate: spec.sample_rate,
            outlet: Outlet::new(CHANNELS.into(), spec.sample_rate),
            samples: Vec::new(),
            wanted: 0,
            written: 0,
            heard: None,
        };
        queue.fill(stream.requested_bytes, &mut server, &mut self.fill)?;
        opened();

        while !stop.is_wanted() {
            queue.look(&mut server)?;
            match server.next(ASK_EVERY)? {
                Some(Message::Wanted(bytes)) => {
                    queue.fill(bytes, &mut server, &mut self.fill)?;
                }
                Some(Message::Killed(_)) => {
                    return Ok(Ending::Lost(Problem::Missing));
                }
                Some(Message::Changed(_)) if self.device.is_none() => {
                    let now = default_sink(&mut server)?;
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

impl Stream for Render {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(&error)))
    }
}

/// What the server will play.
struct Queue {
    channel: u32,
    rate: u32,
    outlet: Outlet,
    samples: Vec<f32>,
    /// Bytes the server asked for that make no whole frame yet.
    wanted: usize,
    /// All frames it ever got.
    written: u64,
    /// How much sound was heard at a moment, in microseconds. Less than nothing at first.
    heard: Option<(i64, Instant)>,
}

impl Queue {
    fn fill(
        &mut self,
        bytes: u32,
        server: &mut Connection,
        fill: &mut Fill,
    ) -> Result<(), ProtocolError> {
        self.wanted += bytes as usize;
        let frames = self.wanted / FRAME;
        self.wanted %= FRAME;
        if frames == 0 {
            return Ok(());
        }

        let until = self.until();
        self.samples.resize(frames * usize::from(CHANNELS), 0.0);
        self.outlet
            .fill(&mut self.samples, until, &mut |piece, latency| {
                fill(piece, Played { latency });
            });
        server.play(self.channel, &self.samples)?;
        self.written += frames as u64;
        Ok(())
    }

    /// Asks now and then how far the device is.
    fn look(&mut self, server: &mut Connection) -> Result<(), ProtocolError> {
        if self.heard.is_some_and(|(_, at)| at.elapsed() < ASK_EVERY) {
            return Ok(());
        }
        let latency: PlaybackLatency = server.ask(&Command::GetPlaybackLatency(LatencyParams {
            channel: self.channel,
            now: SystemTime::now(),
        }))?;
        let taken = micros(latency.read_offset / FRAME.cast_signed() as i64, self.rate);
        let heard = taken.saturating_sub_unsigned(latency.sink_usec);
        self.heard = Some((heard, Instant::now()));
        Ok(())
    }

    /// How long it takes until the next frame is heard.
    fn until(&self) -> Duration {
        let Some((heard, at)) = self.heard else {
            return length(usize::try_from(self.written).unwrap_or(0), self.rate);
        };
        let since = i64::try_from(at.elapsed().as_micros()).unwrap_or(i64::MAX);
        let until = micros(self.written.cast_signed(), self.rate) - heard - since;
        Duration::from_micros(u64::try_from(until).unwrap_or(0))
    }
}

/// How long so many frames are.
fn micros(frames: i64, rate: u32) -> i64 {
    frames.saturating_mul(1_000_000) / i64::from(rate.max(1))
}

fn default_sink(server: &mut Connection) -> Result<Option<CString>, ProtocolError> {
    let info: ServerInfo = server.ask(&Command::GetServerInfo)?;
    Ok(info.default_sink_name)
}
