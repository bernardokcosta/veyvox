//! A decoder of the phone, on a thread of its own.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender, channel},
    },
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

use super::codecs::{ANY, APART, DEEP, IN_TURN, Room, mime};
use crate::{
    CodecError, Decoder, DecoderOutput, Size,
    planes::Places,
    upright::{Plane, Turn, picture},
};

/// How many pictures wait for room at most. With more, what is shown is too old.
const BEHIND: usize = 12;
/// How large pictures are before the first one says it.
const USUAL: (i32, i32) = (1920, 1080);
/// Room for the largest key frame that anybody sends.
const MOST: i32 = 2 << 20;

pub(super) struct PhoneDecoder {
    codec: Codec,
    running: Option<Running>,
}

impl PhoneDecoder {
    pub(super) const fn new(codec: Codec) -> Self {
        Self {
            codec,
            running: None,
        }
    }
}

struct Running {
    tell: Sender<News>,
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
    needs_key: bool,
}

/// What the thread says about itself.
#[derive(Debug, Default)]
struct State {
    failure: Mutex<Option<String>>,
    /// How many pictures wait.
    waiting: AtomicUsize,
}

/// What the thread of a decoder is woken for.
enum News {
    /// There is a place for a picture.
    Room(usize),
    Picture {
        bytes: Vec<u8>,
        rtp: u32,
    },
    Made(Made),
    Failed(String),
    Stop,
}

/// A decoded picture that waits in the decoder.
struct Made {
    index: usize,
    start: usize,
    length: usize,
    rtp: u32,
}

impl Decoder for PhoneDecoder {
    fn name(&self) -> String {
        self.codec.name.clone()
    }

    fn is_hardware(&self) -> bool {
        self.codec.is_hardware
    }

    fn start(&mut self, output: Arc<dyn DecoderOutput>) -> Result<(), CodecError> {
        self.stop();
        let (tell, news) = channel();
        let (opened, is_open) = mpsc::sync_channel(1);
        let state = Arc::new(State::default());
        let of_thread = (self.codec.clone(), tell.clone(), Arc::clone(&state));
        let thread = thread::Builder::new()
            .name("decoder".into())
            .spawn(move || {
                let (codec, tell, state) = of_thread;
                match open(&codec, tell) {
                    Ok(codec) => {
                        // Whoever started it waits for this.
                        let _ = opened.send(Ok(()));
                        if let Err(error) = work(&codec, &news, &state, &*output) {
                            tracing::warn!(%error, "a decoder failed");
                            *state.failure.lock() = Some(error);
                        }
                        // One that failed has stopped already.
                        let _ = codec.stop();
                    }
                    Err(error) => drop(opened.send(Err(error))),
                }
            })
            .map_err(|error| CodecError::Failed(error.to_string()))?;
        self.running = Some(Running {
            tell,
            state,
            thread: Some(thread),
            needs_key: true,
        });
        let opened = is_open.recv();
        let opened = opened.unwrap_or_else(|_| Err(CodecError::Failed("it ended".into())));
        opened.inspect_err(|_| self.stop())
    }

    fn decode(&mut self, bytes: &[u8], rtp: u32, is_key: bool) -> Result<(), CodecError> {
        let running = self
            .running
            .as_mut()
            .ok_or(CodecError::Unsupported("to decode before it started"))?;
        if let Some(failure) = &*running.state.failure.lock() {
            return Err(CodecError::Failed(failure.clone()));
        }
        if running.needs_key && !is_key {
            return Err(CodecError::Broken);
        }
        if running.state.waiting.load(Ordering::Relaxed) >= BEHIND {
            tracing::debug!("the decoder is behind");
            running.needs_key = true;
            return Err(CodecError::Broken);
        }

        running.needs_key = false;
        running.state.waiting.fetch_add(1, Ordering::Relaxed);
        let picture = News::Picture {
            bytes: bytes.to_vec(),
            rtp,
        };
        // It ends only with a failure, which the next picture learns of.
        let _ = running.tell.send(picture);
        Ok(())
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // It may have ended by itself.
        let _ = self.tell.send(News::Stop);
        if self.thread.take().is_some_and(|one| one.join().is_err()) {
            tracing::error!("the thread of a decoder failed");
        }
    }
}

fn open(codec: &Codec, tell: Sender<News>) -> Result<MediaCodec, CodecError> {
    let failed = |error: MediaError| CodecError::Failed(error.to_string());
    let mime = mime(codec.coding);
    let mut codec = MediaCodec::from_codec_name(&codec.name)
        .ok_or_else(|| CodecError::Failed("it is not there any more".into()))?;
    codec
        .set_async_notify_callback(Some(callback(tell)))
        .map_err(failed)?;

    let mut format = MediaFormat::new();
    format.set_str("mime", mime);
    for (key, value) in [
        ("width", USUAL.0),
        ("height", USUAL.1),
        ("max-input-size", MOST),
        ("color-format", ANY),
        ("priority", 0),
        ("low-latency", 1),
    ] {
        format.set_i32(key, value);
    }
    codec
        .configure(&format, None, MediaCodecDirection::Decoder)
        .map_err(failed)?;
    codec.start().map_err(failed)?;
    Ok(codec)
}

/// What the decoder tells, from a thread of the system. Nobody listens any more once it ends.
fn callback(tell: Sender<News>) -> AsyncNotifyCallback {
    let (of_room, of_failure) = (tell.clone(), tell.clone());
    AsyncNotifyCallback {
        on_input_available: Some(Box::new(move |index| {
            let _ = of_room.send(News::Room(index));
        })),
        on_output_available: Some(Box::new(move |index, about| {
            let number = |value: i32| usize::try_from(value).unwrap_or(0);
            let _ = tell.send(News::Made(Made {
                index,
                start: number(about.offset()),
                length: number(about.size()),
                rtp: u32::try_from(about.presentation_time_us()).unwrap_or(0),
            }));
        })),
        on_format_changed: None,
        on_error: Some(Box::new(move |error, action, _| {
            if !action.is_transient() {
                let _ = of_failure.send(News::Failed(error.to_string()));
            }
        })),
    }
}

/// Gives and takes until it is told to stop.
fn work(
    codec: &MediaCodec,
    news: &Receiver<News>,
    state: &State,
    output: &dyn DecoderOutput,
) -> Result<(), String> {
    let failed = |error: MediaError| error.to_string();
    let mut room = VecDeque::new();
    let mut waiting = VecDeque::new();
    while let Ok(next) = news.recv() {
        match next {
            News::Room(index) => room.push_back(index),
            News::Picture { bytes, rtp } => waiting.push_back((bytes, rtp)),
            News::Made(made) => {
                let bytes = codec.output_buffer(made.index);
                let bytes = bytes.and_then(|all| all.get(made.start..made.start + made.length));
                let picture = bytes
                    .filter(|bytes| !bytes.is_empty())
                    .and_then(|bytes| read(bytes, &codec.output_format(), Turn::None));
                codec
                    .release_output_buffer_by_index(made.index, false)
                    .map_err(failed)?;
                if let Some(picture) = picture {
                    output.decoded(Arc::new(picture), made.rtp);
                }
            }
            News::Failed(failure) => return Err(failure),
            News::Stop => return Ok(()),
        }

        while let (Some(index), Some((bytes, _))) = (room.front(), waiting.front()) {
            let to = codec.input_buffer(*index);
            let to = to.and_then(|room| room.get_mut(..bytes.len()));
            let to = to.ok_or("a picture is larger than there is room")?;
            to.write_copy_of_slice(bytes);
            if let (Some(index), Some((bytes, rtp))) = (room.pop_front(), waiting.pop_front()) {
                state.waiting.fetch_sub(1, Ordering::Relaxed);
                codec
                    .queue_input_buffer_by_index(index, 0, bytes.len(), rtp.into(), 0)
                    .map_err(failed)?;
            }
        }
    }
    Ok(())
}

/// Where a decoder puts the pictures of this format.
fn layout(format: &MediaFormat, whole: Size) -> Option<Places> {
    if let Some(places) = format.buffer("image-data").and_then(Places::said) {
        return Some(places);
    }
    let room = Room::of(format, whole);
    if ![IN_TURN, APART, ANY, DEEP].contains(&room.colours) {
        tracing::warn!(colours = room.colours, "a decoder has colours nobody knows");
        return None;
    }
    Some(room.places())
}

/// Copies a picture out of the memory of a decoder.
pub(super) fn read(bytes: &[u8], format: &MediaFormat, turn: Turn) -> Option<crate::MemoryPicture> {
    let number = |key| format.i32(key).and_then(|it| u32::try_from(it).ok());
    let whole = Size::new(number("width")?, number("height")?);
    let layout = layout(format, whole)?;
    // Codecs work with whole blocks. This is what of them belongs to the picture.
    let (left, top) = (
        number("crop-left").unwrap_or(0) as usize & !1,
        number("crop-top").unwrap_or(0) as usize & !1,
    );
    let pixels = |last, first: usize, whole: u32| {
        number(last).map_or(whole, |last| last + 1 - u32::try_from(first).unwrap_or(0))
    };
    // What is left over of an odd side is one line that nobody misses.
    let size = Size::new(
        pixels("crop-right", left, whole.width) & !1,
        pixels("crop-bottom", top, whole.height) & !1,
    );
    let colour = |start: usize| start + top / 2 * layout.stride + left / 2 * layout.step;
    let planes = [
        Plane {
            bytes: bytes
                .get(layout.light + top * layout.light_stride + left * layout.light_step..)?,
            stride: layout.light_stride,
            step: layout.light_step,
        },
        Plane {
            bytes: bytes.get(colour(layout.blue)..)?,
            stride: layout.stride,
            step: layout.step,
        },
        Plane {
            bytes: bytes.get(colour(layout.red)..)?,
            stride: layout.stride,
            step: layout.step,
        },
    ];
    Some(picture(planes, size, turn))
}
