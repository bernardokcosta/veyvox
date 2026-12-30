//! What the computer plays, without one program.
//!
//! The server can only give all that a device plays, or one stream alone. So each stream of
//! the other programs is heard alone, and they are added here.

use std::{
    ffi::CStr,
    time::{Duration, Instant},
};

use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    ClientInfo, ClientInfoList, Command, CreateRecordStreamReply, Prop, Props, ProtocolError,
    PulseError, RecordStreamParams, SinkInfoList, SinkInputInfo, SinkInputInfoList,
    SubscriptionEvent, SubscriptionEventFacility, SubscriptionEventType, SubscriptionMask,
};

use super::{
    BYTES, called,
    connection::{Connection, Message},
    floats, pieces, problem,
    processes::parent,
    stereo,
};
use crate::{
    PIECE_TIME, ProcessId, RATE,
    loopback::HearAll,
    processes::is_within,
    together::Together,
    worker::{Ending, Stop, Stream},
};

/// How much a stream gives at a time, in pieces. It makes devices play in steps of that,
/// so less would cost everybody power.
const STEP: usize = 2;
/// How soon to look again at a stream that has no device yet.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

pub(super) struct Everything {
    without: ProcessId,
    hear: HearAll,
}

impl Everything {
    pub(super) fn new(without: ProcessId, hear: HearAll) -> Self {
        Self { without, hear }
    }

    fn work(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, ProtocolError> {
        let mut server = Connection::open()?;
        let _waking = server.until(stop)?;
        server.subscribe(SubscriptionMask::SINK_INPUT)?;
        let mut streams = Streams {
            without: self.without,
            open: Vec::new(),
            again: None,
        };
        let mut together = Together::new(Instant::now());
        streams.refresh(&mut server, &mut together)?;
        opened();

        while !stop.is_wanted() {
            let mut is_changed = streams.again.is_some_and(|at| at <= Instant::now());
            match server.next(PIECE_TIME)? {
                Some(Message::Sound { channel, bytes }) => {
                    let samples = bytes.as_chunks::<BYTES>().0;
                    let samples = samples.iter().map(|bytes| f32::from_le_bytes(*bytes));
                    together.push(&channel, samples, Instant::now());
                }
                Some(Message::Killed(channel)) => {
                    // It ended, or goes to another device and has to be opened there.
                    streams.open.retain(|stream| stream.channel != channel);
                    together.remove(&channel);
                    is_changed = true;
                }
                Some(Message::Changed(event)) => {
                    is_changed |= is_other(event);
                }
                _ => {}
            }
            if is_changed {
                streams.refresh(&mut server, &mut together)?;
            }
            while let Some(piece) = together.next(Instant::now()) {
                (self.hear)(&piece);
            }
        }
        Ok(Ending::Stopped)
    }
}

impl Stream for Everything {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(&error)))
    }
}

/// Whether there may be other streams. Each change of a volume is told, too.
fn is_other(event: SubscriptionEvent) -> bool {
    event.event_facility == SubscriptionEventFacility::SinkInput
        && event.event_type != SubscriptionEventType::Changed
}

/// A stream of another program that is heard.
struct Open {
    /// What the server calls the stream.
    input: u32,
    /// What it calls the one that records it.
    channel: u32,
}

struct Streams {
    without: ProcessId,
    open: Vec<Open>,
    /// When to look again, because a new stream had no device yet.
    again: Option<Instant>,
}

impl Streams {
    /// Hears what plays now, and nothing else.
    fn refresh(
        &mut self,
        server: &mut Connection,
        together: &mut Together<u32>,
    ) -> Result<(), ProtocolError> {
        let inputs: SinkInputInfoList = server.ask(&Command::GetSinkInputInfoList)?;
        let clients: ClientInfoList = server.ask(&Command::GetClientInfoList)?;
        let sinks: SinkInfoList = server.ask(&Command::GetSinkInfoList)?;

        let (stay, go) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|stream| inputs.iter().any(|input| input.index == stream.input));
        self.open = stay;
        self.again = None;
        for Open { channel, .. } in go {
            together.remove(&channel);
            // The server may have ended it already.
            settled(server.tell(&Command::DeleteRecordStream(channel)))?;
        }

        for input in inputs {
            let is_open = self.open.iter().any(|stream| stream.input == input.index);
            if is_open || !is_heard(&input, &clients, self.without) {
                continue;
            }
            let sink = sinks.iter().find(|sink| sink.index == input.sink_index);
            let Some(source) = sink.and_then(|sink| sink.monitor_source_index) else {
                self.again = Some(Instant::now() + LOOK_AGAIN);
                continue;
            };
            if let Some(channel) = settled(record(server, source, input.index))? {
                together.add(channel, Instant::now());
                self.open.push(Open {
                    input: input.index,
                    channel,
                });
            }
        }
        Ok(())
    }
}

/// Records a stream alone.
fn record(server: &mut Connection, source: u32, input: u32) -> Result<u32, ProtocolError> {
    let spec = floats(2, RATE);
    let stream: CreateRecordStreamReply =
        server.ask(&Command::CreateRecordStream(RecordStreamParams {
            sample_spec: spec,
            channel_map: stereo(),
            source_index: Some(source),
            direct_on_input_index: Some(input),
            buffer_attr: BufferAttr {
                fragment_size: pieces(STEP, spec),
                ..Default::default()
            },
            flags: StreamFlags {
                adjust_latency: true,
                // Listening is no reason to keep a device awake.
                no_inhibit_auto_suspend: true,
                ..Default::default()
            },
            props: called(c"Shared sound"),
            ..Default::default()
        }))?;
    Ok(stream.channel)
}

/// Streams come and go while they are asked about: one that is gone is no error.
fn settled<T>(result: Result<T, ProtocolError>) -> Result<Option<T>, ProtocolError> {
    match result {
        Ok(done) => Ok(Some(done)),
        Err(ProtocolError::ServerError(error @ PulseError::AccessDenied)) => {
            Err(ProtocolError::ServerError(error))
        }
        Err(ProtocolError::ServerError(error)) => {
            tracing::debug!(%error, "what a program plays is not heard");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Whether a stream is of a program that shall be heard.
fn is_heard(input: &SinkInputInfo, clients: &[ClientInfo], without: ProcessId) -> bool {
    let client = clients
        .iter()
        .find(|client| Some(client.index) == input.client_index);
    // The server itself plays what one device gets on another one. That was heard already.
    if input.owner_module_index.is_some() && client.is_none() {
        return false;
    }
    let is_filter = input.props.get_bytes(c"node.link-group").is_some();
    let props = [Some(&input.props), client.map(|client| &client.props)];
    let is_without = props
        .into_iter()
        .flatten()
        .flat_map(processes)
        .any(|process| is_within(process, without, parent));
    !is_filter && !is_without
}

/// All programs a stream says it is of. One that runs in a box can have two numbers: one
/// inside, one outside.
fn processes(props: &Props) -> impl Iterator<Item = ProcessId> {
    [
        props.get(Prop::ApplicationProcessId),
        props.get_bytes(c"pipewire.sec.pid"),
    ]
    .into_iter()
    .flatten()
    .filter_map(|value| {
        let text = CStr::from_bytes_until_nul(value).ok()?.to_str().ok()?;
        text.parse().ok().map(ProcessId)
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    const CLIENT: u32 = 3;

    fn props(process: u32) -> Props {
        let mut props = Props::new();
        let process = CString::new(process.to_string()).unwrap();
        props.set(Prop::ApplicationProcessId, process);
        props
    }

    fn input(client: Option<u32>, props: Props) -> SinkInputInfo {
        SinkInputInfo {
            client_index: client,
            props,
            ..Default::default()
        }
    }

    fn client(props: Props) -> ClientInfo {
        ClientInfo {
            index: CLIENT,
            props,
            ..Default::default()
        }
    }

    #[test]
    fn this_program_is_left_out_whether_its_stream_or_its_client_says_it() {
        let own = || props(std::process::id());
        let by_stream = input(None, own());
        let by_client = input(Some(CLIENT), Props::new());

        assert!(!is_heard(&by_stream, &[], ProcessId::own()));
        assert!(!is_heard(&by_client, &[client(own())], ProcessId::own()));
    }

    #[test]
    fn others_are_heard_also_if_nobody_knows_who_they_are() {
        let other = input(Some(CLIENT), props(1));
        let unknown = input(Some(CLIENT), Props::new());

        for input in [other, unknown] {
            assert!(is_heard(&input, &[client(Props::new())], ProcessId::own()));
        }
    }

    #[test]
    fn what_the_server_plays_again_is_not_heard_twice() {
        let mut again = input(None, Props::new());
        again.owner_module_index = Some(1);

        assert!(!is_heard(&again, &[], ProcessId::own()));
    }
}
