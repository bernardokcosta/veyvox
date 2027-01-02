//! An encoder of the phone, on a thread of its own.

use std::{
    collections::VecDeque,
    mem::MaybeUninit,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use ndk::{
    media::{
        media_codec::{AsyncNotifyCallback, MediaCodec, MediaCodecDirection},
        media_format::MediaFormat,
    },
    media_error::MediaError,
};
use parking_lot::Mutex;
use veyvox_java::Codec;

use super::codecs::{ANY, APART, IN_TURN, Room, coding, mime, number_of};
use crate::{
    CodecError, Encoded, Encoder, EncoderOutput, EncoderSetup, MemoryPicture, Part, Picture,
    Profile, Size, Stamp,
    inbox::{Inbox, Task, Waiting},
};

/// Encoders of phones work on more than one picture at a time, and give nothing before.
const MOST_INSIDE: u32 = 3;
/// `AMEDIACODEC_BUFFER_FLAG_…`.
const IS_KEY: u32 = 1;
const IS_SETUP: u32 = 2;
/// `MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR`.
const STEADY: i32 = 2;
/// Seconds between key frames that nobody asked for. Whoever misses one asks.
const RARELY: i32 = 3600;

pub(super) struct PhoneEncoder {
    codec: Codec,
    profile: Profile,
    running: Option<Running>,
}

impl PhoneEncoder {
    pub(super) const fn new(codec: Codec, profile: Profile) -> Self {
        Self {
            codec,
            profile,
            running: None,
        }
    }
}

struct Running {
    inbox: Arc<Inbox>,
    output: Arc<dyn EncoderOutput>,
    thread: Option<JoinHandle<()>>,
}

impl Encoder for PhoneEncoder {
    fn name(&self) -> String {
        self.codec.name.clone()
    }

    fn is_hardware(&self) -> bool {
        self.codec.is_hardware
    }

    fn holds_rate(&self) -> bool {
        true
    }

    fn start(
        &mut self,
        setup: &EncoderSetup,
        output: Arc<dyn EncoderOutput>,
    ) -> Result<(), CodecError> {
        self.stop();
        let setup = EncoderSetup {
            profile: self.profile,
            rate: setup.rate.max(1),
            ..*setup
        };
        if setup.size != setup.size.even() {
            return Err(CodecError::Unsupported("a picture with an odd side"));
        }

        let inbox = Arc::new(Inbox::new(&setup));
        let (tell, told) = mpsc::sync_channel(1);
        let (codec, of_thread) = (
            self.codec.clone(),
            (Arc::clone(&inbox), Arc::clone(&output)),
        );
        let thread = thread::Builder::new()
            .name("encoder".into())
            .spawn(move || {
                let (inbox, output) = of_thread;
                match Session::open(&codec, &setup, &inbox) {
                    Ok(mut session) => {
                        // Whoever started it waits for this.
                        let _ = tell.send(Ok(()));
                        if let Err(error) = session.work(&inbox, &*output) {
                            inbox.fail(error.to_string());
                        }
                    }
                    Err(error) => drop(tell.send(Err(error))),
                }
            })
            .map_err(|error| CodecError::Failed(error.to_string()))?;
        let opened = told.recv();
        self.running = Some(Running {
            inbox,
            output,
            thread: Some(thread),
        });
        let opened = opened.unwrap_or_else(|_| Err(CodecError::Failed("it ended".into())));
        opened.inspect_err(|_| self.stop())
    }

    fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        stamp: Stamp,
        is_key: bool,
    ) -> Result<(), CodecError> {
        let running = self
            .running
            .as_ref()
            .ok_or(CodecError::Unsupported("to encode before it started"))?;
        let late = running.inbox.offer(Waiting {
            picture,
            stamp,
            is_key,
        })?;
        if let Some(late) = late {
            running.output.dropped(late);
        }
        Ok(())
    }

    fn set_rate(&mut self, bitrate: u32, _rate: f64) {
        if let Some(running) = &self.running {
            running.inbox.set_rate(bitrate);
        }
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.inbox.stop();
        if self.thread.take().is_some_and(|one| one.join().is_err()) {
            tracing::error!("the thread of an encoder failed");
        }
    }
}

/// Something that the encoder made.
#[derive(Debug, Clone, Copy)]
struct Made {
    index: usize,
    start: usize,
    length: usize,
    /// The number of the picture.
    number: i64,
    flags: u32,
}

/// What the encoder tells from its own thread.
#[derive(Debug, Default)]
struct Told {
    /// Places with room for a picture.
    room: VecDeque<usize>,
    made: VecDeque<Made>,
}

struct Session {
    codec: MediaCodec,
    profile: Profile,
    told: Arc<Mutex<Told>>,
    size: Size,
    room: Room,
    /// What a key frame needs before it. Not every phone puts it there when it is asked to, and
    /// some take no such wish.
    setup: Vec<u8>,
    /// What is inside, by the number of the picture.
    inside: VecDeque<(i64, Stamp)>,
    count: i64,
    rate: u32,
}

fn failed(error: MediaError) -> CodecError {
    CodecError::Failed(error.to_string())
}

impl Session {
    fn open(about: &Codec, setup: &EncoderSetup, inbox: &Arc<Inbox>) -> Result<Self, CodecError> {
        // Names of codecs have no zero in them, which is all that could go wrong here.
        let mut codec = MediaCodec::from_codec_name(&about.name)
            .ok_or_else(|| CodecError::Failed("it is not there any more".into()))?;
        let told = Arc::new(Mutex::new(Told::default()));
        let (of_room, of_made) = (Arc::clone(&told), Arc::clone(&told));
        let inboxes = (Arc::clone(inbox), Arc::clone(inbox), Arc::clone(inbox));
        codec
            .set_async_notify_callback(Some(AsyncNotifyCallback {
                on_input_available: Some(Box::new(move |index| {
                    of_room.lock().room.push_back(index);
                    inboxes.0.want();
                })),
                on_output_available: Some(Box::new(move |index, about| {
                    let number = |value: i32| usize::try_from(value).unwrap_or(0);
                    let made = Made {
                        index,
                        start: number(about.offset()),
                        length: number(about.size()),
                        number: about.presentation_time_us(),
                        flags: about.flags(),
                    };
                    of_made.lock().made.push_back(made);
                    if made.flags & IS_SETUP == 0 {
                        inboxes.1.made();
                    }
                })),
                on_format_changed: None,
                on_error: Some(Box::new(move |error, action, _| {
                    if !action.is_transient() {
                        inboxes.2.fail(error.to_string());
                    }
                })),
            }))
            .map_err(failed)?;

        codec
            .configure(&format(about, setup)?, None, MediaCodecDirection::Encoder)
            .map_err(failed)?;
        let room = Room::of(&codec.input_format(), setup.size);
        if ![IN_TURN, APART, ANY].contains(&room.colours) {
            return Err(CodecError::Unsupported("these colours"));
        }
        codec.start().map_err(failed)?;
        Ok(Self {
            codec,
            profile: setup.profile,
            told,
            size: setup.size,
            room,
            setup: Vec::new(),
            inside: VecDeque::new(),
            count: 0,
            rate: setup.rate,
        })
    }

    fn work(&mut self, inbox: &Inbox, output: &dyn EncoderOutput) -> Result<(), CodecError> {
        loop {
            match inbox.wait(MOST_INSIDE) {
                Task::Take => self.take(inbox, output)?,
                Task::LeaveOut(stamp) => output.dropped(stamp),
                Task::Give(waiting, bitrate) => {
                    if let Some(bitrate) = bitrate {
                        let mut change = MediaFormat::new();
                        change.set_i32("video-bitrate", number(bitrate));
                        self.codec.set_parameters(change).map_err(failed)?;
                    }
                    self.give(waiting)?;
                }
                Task::Stop => {
                    // What is inside is not encoded any more.
                    for (_, stamp) in self.inside.drain(..) {
                        output.dropped(stamp);
                    }
                    return Ok(());
                }
            }
        }
    }

    fn give(&mut self, waiting: Waiting) -> Result<(), CodecError> {
        let Some(index) = self.told.lock().room.pop_front() else {
            return Err(CodecError::Failed(
                "it has no room that it said it has".into(),
            ));
        };
        if waiting.is_key {
            let mut change = MediaFormat::new();
            change.set_i32("request-sync", 0);
            self.codec.set_parameters(change).map_err(failed)?;
        }

        let picture = waiting.picture;
        let picture = if picture.size() == self.size {
            picture
        } else {
            let whole = Part::all(picture.size());
            picture.part(whole, self.size)
        };
        let to = self
            .codec
            .input_buffer(index)
            .ok_or_else(|| CodecError::Failed("it gives no room".into()))?;
        let length = write(&*picture, self.room, self.size, to)?;

        self.count += 1;
        self.inside.push_back((self.count, waiting.stamp));
        // The encoder shares what there is room for by the times of the pictures.
        let time = self.count * 1_000_000 / i64::from(self.rate);
        self.codec
            .queue_input_buffer_by_index(index, 0, length, time.cast_unsigned(), 0)
            .map_err(failed)
    }

    fn take(&mut self, inbox: &Inbox, output: &dyn EncoderOutput) -> Result<(), CodecError> {
        loop {
            let Some(made) = self.told.lock().made.pop_front() else {
                return Ok(());
            };
            let bytes = self.codec.output_buffer(made.index);
            let bytes = bytes.and_then(|all| all.get(made.start..made.start + made.length));
            let is_setup = made.flags & IS_SETUP != 0;
            if is_setup {
                self.setup = bytes.unwrap_or_default().to_vec();
            } else {
                // Without pictures that need later ones they come out as they went in.
                let of = |it: &(i64, Stamp)| it.0 * 1_000_000 / i64::from(self.rate);
                while self.inside.front().is_some_and(|it| of(it) < made.number) {
                    if let Some((_, stamp)) = self.inside.pop_front() {
                        inbox.spent(0);
                        output.dropped(stamp);
                    }
                }
                let stamp = self.inside.pop_front().map(|(_, stamp)| stamp);
                let is_key = made.flags & IS_KEY != 0;
                if stamp.is_some() {
                    inbox.spent(bytes.map_or(0, <[u8]>::len));
                }
                match (bytes.filter(|bytes| !bytes.is_empty()), stamp) {
                    (Some(bytes), Some(stamp)) => {
                        let whole;
                        let is_whole = crate::annex_b::has_sequence(self.profile, bytes);
                        let bytes = if is_key && !is_whole {
                            whole = [&self.setup[..], bytes].concat();
                            &whole
                        } else {
                            bytes
                        };
                        output.encoded(Encoded {
                            stamp,
                            size: self.size,
                            is_key,
                            bytes,
                        });
                    }
                    (None, Some(stamp)) => output.dropped(stamp),
                    (_, None) => {}
                }
            }
            self.codec
                .release_output_buffer_by_index(made.index, false)
                .map_err(failed)?;
            if !is_setup {
                return Ok(());
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // One that failed has stopped already.
        let _ = self.codec.stop();
    }
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn format(about: &Codec, setup: &EncoderSetup) -> Result<MediaFormat, CodecError> {
    let profile = number_of(setup.profile, about).ok_or(CodecError::Unsupported("this profile"))?;
    let colours = [IN_TURN, APART, ANY]
        .into_iter()
        .find(|colours| about.colours.contains(colours))
        .ok_or(CodecError::Unsupported("these colours"))?;
    let mut format = MediaFormat::new();
    format.set_str("mime", mime(coding(setup.profile)));
    for (key, value) in [
        ("width", number(setup.size.width)),
        ("height", number(setup.size.height)),
        ("bitrate", number(setup.bitrate)),
        ("bitrate-mode", STEADY),
        ("frame-rate", number(setup.rate)),
        ("i-frame-interval", RARELY),
        ("color-format", colours),
        ("profile", profile),
        // Somebody waits for each picture.
        ("priority", 0),
        ("latency", 1),
        ("max-bframes", 0),
        // Narrow, with the numbers of BT.601, as everybody in a call takes them.
        ("color-range", 2),
        ("color-standard", 4),
        ("color-transfer", 3),
    ] {
        format.set_i32(key, value);
    }
    Ok(format)
}

/// Copies a picture to where an encoder has room for it, and says how much that is.
fn write(
    picture: &dyn Picture,
    room: Room,
    size: Size,
    to: &mut [MaybeUninit<u8>],
) -> Result<usize, CodecError> {
    let unreadable = |_| CodecError::Failed("a picture cannot be read".into());
    let copy;
    let planes = if let Some(planes) = picture.planes() {
        planes
    } else {
        copy = MemoryPicture::copy_of(picture).map_err(unreadable)?;
        copy.planes()
            .ok_or(CodecError::Unsupported("this picture"))?
    };

    let layout = room.places();
    let colours = size.colours();
    let (width, half) = (size.width as usize, colours.width as usize);
    let last = layout.red + (colours.height as usize - 1) * layout.stride;
    let length = last + (half - 1) * layout.step + 1;
    if to.len() < length {
        return Err(CodecError::Failed("it has too little room".into()));
    }
    let lines = to
        .chunks_mut(room.stride)
        .zip(planes.y.chunks(planes.y_stride));
    for (to, from) in lines.take(size.height as usize) {
        to[..width].write_copy_of_slice(&from[..width]);
    }
    let lines = planes
        .u
        .chunks(planes.uv_stride)
        .zip(planes.v.chunks(planes.uv_stride));
    for (index, (blue, red)) in lines.take(colours.height as usize).enumerate() {
        let start = index * layout.stride;
        if layout.step == 1 {
            to[layout.blue + start..][..half].write_copy_of_slice(&blue[..half]);
            to[layout.red + start..][..half].write_copy_of_slice(&red[..half]);
        } else {
            let pairs = to[layout.blue + start..][..2 * half].as_chunks_mut::<2>().0;
            for ((pair, blue), red) in pairs.iter_mut().zip(blue).zip(red) {
                pair[0].write(*blue);
                pair[1].write(*red);
            }
        }
    }
    Ok(length)
}
