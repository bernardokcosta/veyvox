//! Films and songs, read and decoded by the phone. It does the reading in a process of its
//! own, and asks for the bytes.

use std::{
    ffi::c_void,
    ptr::NonNull,
    slice,
    sync::Arc,
    time::Duration,
};

use ndk::media::{
    media_codec::{
        DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
    },
    media_format::MediaFormat,
};
use ndk_sys::{
    AMediaDataSource, AMediaDataSource_delete, AMediaDataSource_new,
    AMediaDataSource_setGetSize, AMediaDataSource_setReadAt, AMediaDataSource_setUserdata,
    AMediaExtractor, AMediaExtractor_advance, AMediaExtractor_delete, AMediaExtractor_getSampleTime,
    AMediaExtractor_getSampleTrackIndex, AMediaExtractor_getTrackCount,
    AMediaExtractor_getTrackFormat, AMediaExtractor_new, AMediaExtractor_readSampleData,
    AMediaExtractor_seekTo, AMediaExtractor_selectTrack, AMediaExtractor_setDataSourceCustom,
    AMediaExtractor_unselectTrack, SeekMode, media_status_t,
};
use parking_lot::Mutex;

use super::{codecs::ANY, decoder::read};
use crate::{
    FileSource, FilmFacts, FilmPart, FilmPicture, Picture as _, Size, Unplayable, Written,
    film::samples, upright::Turn,
};

/// How long to wait for a codec that has no room.
const PATIENCE: Duration = Duration::from_millis(10);
/// `MediaCodec.BUFFER_FLAG_END_OF_STREAM`.
const LAST: u32 = 4;
/// `MediaFormat.COLOR_RANGE_FULL`.
const FULL: i32 = 1;

/// A film or a song that is read. All of it happens on the thread that asks.
pub struct FilmFile {
    pictures: Option<Stream>,
    sound: Option<Stream>,
    facts: FilmFacts,
    // Goes last: the codecs do not know it, but it is what they are fed from.
    reader: Reader,
}

/// The pictures or the sound of a film.
struct Stream {
    track: usize,
    codec: MediaCodec,
    turn: Turn,
    /// Whether it knows that nothing more comes.
    is_told: bool,
    /// Whether nothing more comes out of it.
    is_over: bool,
}

/// What came out of a codec.
enum Output {
    Part(FilmPart),
    /// Nothing, but there may be more at once.
    Skipped,
    /// Nothing now.
    Empty,
}

impl FilmFile {
    /// Opens it, and reads until it is clear what is in it. How many threads work on it is the
    /// business of the phone.
    ///
    /// # Errors
    ///
    /// If it is neither film nor song, or the phone cannot decode it.
    pub fn open(source: impl FileSource + 'static, _threads: u32) -> Result<Self, Unplayable> {
        let reader = Reader::open(Box::new(source))?;
        let mut film = Self {
            pictures: None,
            sound: None,
            facts: FilmFacts {
                length_us: None,
                size: None,
                has_sound: false,
            },
            reader,
        };
        for track in 0..film.reader.tracks() {
            if let Some(format) = film.reader.format(track) {
                film.add(track, format);
            }
        }
        if film.pictures.is_none() && film.sound.is_none() {
            return Err(Unplayable("nothing in it can be decoded".into()));
        }
        Ok(film)
    }

    /// Takes a track, if it is the first of its kind that can be decoded.
    fn add(&mut self, track: usize, mut format: MediaFormat) {
        let Some(kind) = format.str("mime").map(str::to_owned) else {
            return;
        };
        let is_picture = kind.starts_with("video/");
        let place = if is_picture {
            &mut self.pictures
        } else if kind.starts_with("audio/") {
            &mut self.sound
        } else {
            return;
        };
        if place.is_some() {
            return;
        }

        let length = format.i64("durationUs");
        let length = length.and_then(|length| u64::try_from(length).ok());
        let number = |key| format.i32(key).and_then(|it| u32::try_from(it).ok());
        let turn = Turn::of(number("rotation-degrees").unwrap_or(0));
        let size = number("width").zip(number("height"));
        if is_picture {
            format.set_i32("color-format", ANY);
        }
        let Some(codec) = start(&kind, &format) else {
            tracing::debug!(kind, "the phone does not decode this");
            return;
        };
        self.reader.select(track);
        *place = Some(Stream {
            track,
            codec,
            turn,
            is_told: false,
            is_over: false,
        });

        self.facts.length_us = self.facts.length_us.max(length);
        if is_picture {
            self.facts.size = size.map(|(width, height)| turn.size(Size::new(width, height)));
        } else {
            self.facts.has_sound = true;
        }
    }

    /// What it says about itself.
    #[must_use]
    pub const fn facts(&self) -> FilmFacts {
        self.facts
    }

    /// Reads on. What is broken is left out.
    ///
    /// # Errors
    ///
    /// Never here: a codec that fails is the end of what it decodes.
    #[expect(clippy::unnecessary_wraps, reason = "on computers it can fail")]
    pub fn read_on(&mut self) -> Result<FilmPart, Unplayable> {
        if let Some(part) = self.take(Duration::ZERO) {
            return Ok(part);
        }
        let is_over = |stream: &Option<Stream>| stream.as_ref().is_none_or(|it| it.is_over);
        if is_over(&self.pictures) && is_over(&self.sound) {
            return Ok(FilmPart::End);
        }
        if self.feed() {
            return Ok(FilmPart::Nothing);
        }
        Ok(self.take(PATIENCE).unwrap_or(FilmPart::Nothing))
    }

    /// Something that was decoded.
    fn take(&mut self, patience: Duration) -> Option<FilmPart> {
        for (is_picture, place) in [(true, &mut self.pictures), (false, &mut self.sound)] {
            while let Some(stream) = place.as_mut().filter(|stream| !stream.is_over) {
                match stream.take(is_picture, patience) {
                    Ok(Output::Part(part)) => return Some(part),
                    Ok(Output::Skipped) => {}
                    Ok(Output::Empty) => break,
                    Err(error) => {
                        tracing::warn!(is_picture, %error, "a codec failed");
                        self.reader.unselect(stream.track);
                        *place = None;
                    }
                }
            }
        }
        None
    }

    /// Gives a codec the next of the file, unless it has no room for it.
    fn feed(&mut self) -> bool {
        let next = self.reader.track();
        let mut is_fed = false;
        for stream in [&mut self.pictures, &mut self.sound].into_iter().flatten() {
            let is_due = next.map_or(!stream.is_told, |track| track == stream.track);
            if is_due {
                is_fed |= stream.feed(next.map(|_| &self.reader));
            }
        }
        is_fed
    }

    /// Reads on from the last place before this one that a picture can be had from. What
    /// comes from there on may still be before it.
    ///
    /// # Errors
    ///
    /// If this place cannot be found. Then it goes on as before.
    pub fn seek(&mut self, at_us: i64) -> Result<(), Unplayable> {
        self.reader.seek(at_us)?;
        for stream in [&mut self.pictures, &mut self.sound].into_iter().flatten() {
            if let Err(error) = stream.codec.flush() {
                return Err(Unplayable(error.to_string()));
            }
            stream.is_told = false;
            stream.is_over = false;
        }
        Ok(())
    }
}

/// A decoder for this, if the phone has one.
fn start(kind: &str, format: &MediaFormat) -> Option<MediaCodec> {
    let codec = MediaCodec::from_decoder_type(kind)?;
    let started = codec
        .configure(format, None, MediaCodecDirection::Decoder)
        .and_then(|()| codec.start());
    if let Err(error) = started {
        tracing::warn!(kind, %error, "a decoder does not start");
        return None;
    }
    Some(codec)
}

impl Stream {
    fn feed(&mut self, reader: Option<&Reader>) -> bool {
        let Ok(DequeuedInputBufferResult::Buffer(mut room)) =
            self.codec.dequeue_input_buffer(Duration::ZERO)
        else {
            return false;
        };
        let read = reader.and_then(|reader| {
            let to = room.buffer_mut();
            #[expect(unsafe_code, reason = "C fills it")]
            // SAFETY: the reader only writes, and says how much.
            let to = unsafe { slice::from_raw_parts_mut(to.as_mut_ptr().cast::<u8>(), to.len()) };
            Some((reader.read(to)?, reader.time()))
        });
        let given = match read {
            Some((length, at_us)) => {
                // Sound can begin before zero, and comes back with the same time.
                let given = self
                    .codec
                    .queue_input_buffer(room, 0, length, at_us.cast_unsigned(), 0);
                if let Some(reader) = reader {
                    reader.go_on();
                }
                given
            }
            None => {
                self.is_told = true;
                self.codec.queue_input_buffer(room, 0, 0, 0, LAST)
            }
        };
        if let Err(error) = given {
            tracing::debug!(%error, "a codec does not take it");
        }
        true
    }

    fn take(&mut self, is_picture: bool, patience: Duration) -> Result<Output, String> {
        let taken = self.codec.dequeue_output_buffer(patience);
        let made = match taken.map_err(|error| error.to_string())? {
            DequeuedOutputBufferInfoResult::Buffer(made) => made,
            DequeuedOutputBufferInfoResult::TryAgainLater => return Ok(Output::Empty),
            _ => return Ok(Output::Skipped),
        };
        let about = made.info();
        self.is_over = about.flags() & LAST != 0;
        let at_us = about.presentation_time_us();
        let place = |value: i32| usize::try_from(value).unwrap_or(0);
        let (start, length) = (place(about.offset()), place(about.size()));
        let bytes = made.buffer().get(start..start + length);
        let bytes = bytes.filter(|bytes| !bytes.is_empty());

        let format = self.codec.output_format();
        let part = bytes.and_then(|bytes| {
            if is_picture {
                let picture = picture(bytes, &format, self.turn)?;
                Some(FilmPart::Picture(at_us, picture))
            } else {
                sound(bytes, &format, at_us)
            }
        });
        let released = self.codec.release_output_buffer(made, false);
        released.map_err(|error| error.to_string())?;
        Ok(part.map_or(Output::Skipped, Output::Part))
    }
}

fn picture(bytes: &[u8], format: &MediaFormat, turn: Turn) -> Option<FilmPicture> {
    let picture = read(bytes, format, turn)?;
    let size = picture.size();
    Some(FilmPicture {
        picture: Arc::new(picture),
        // `MediaFormat.COLOR_STANDARD_…`. If a film does not say it, large ones are written
        // like television.
        written: match format.i32("color-standard") {
            Some(1) => Written::Bt709,
            Some(6) => Written::Bt2020,
            None if size.width.min(size.height) >= 720 => Written::Bt709,
            _ => Written::Bt601,
        },
        is_full: format.i32("color-range") == Some(FULL),
    })
}

fn sound(bytes: &[u8], format: &MediaFormat, at_us: i64) -> Option<FilmPart> {
    let number = |key| format.i32(key).and_then(|it| u32::try_from(it).ok());
    Some(FilmPart::Sound {
        at_us,
        rate: number("sample-rate")?,
        channels: number("channel-count")? as usize,
        samples: samples(bytes, format.i32("pcm-encoding"))?,
    })
}

/// What takes a file apart.
struct Reader {
    extractor: NonNull<AMediaExtractor>,
    /// Both are used by the extractor until it is gone.
    bytes: NonNull<AMediaDataSource>,
    shelf: NonNull<Shelf>,
}

// SAFETY: neither belongs to a thread, and one at a time uses them.
#[expect(unsafe_code, reason = "raw pointers are never `Send` by themselves")]
unsafe impl Send for Reader {}

/// The bytes, and where the next one is.
struct Shelf(Mutex<(Box<dyn FileSource>, u64)>);

#[expect(unsafe_code, reason = "the extractor of Android is C")]
impl Reader {
    fn open(source: Box<dyn FileSource>) -> Result<Self, Unplayable> {
        let missing = || Unplayable("the phone has no memory".into());
        // SAFETY: nothing is needed for these, and what they need is checked by them. What
        // `shelf` points to lives until `drop`, when nobody asks any more.
        unsafe {
            let extractor = NonNull::new(AMediaExtractor_new()).ok_or_else(missing)?;
            let Some(bytes) = NonNull::new(AMediaDataSource_new()) else {
                AMediaExtractor_delete(extractor.as_ptr());
                return Err(missing());
            };
            let shelf = Box::leak(Box::new(Shelf(Mutex::new((source, 0)))));
            let shelf = NonNull::from(shelf);
            let reader = Self {
                extractor,
                bytes,
                shelf,
            };
            AMediaDataSource_setUserdata(bytes.as_ptr(), shelf.as_ptr().cast());
            AMediaDataSource_setReadAt(bytes.as_ptr(), Some(read_at));
            AMediaDataSource_setGetSize(bytes.as_ptr(), Some(size));
            let status = AMediaExtractor_setDataSourceCustom(extractor.as_ptr(), bytes.as_ptr());
            if status != media_status_t::AMEDIA_OK {
                return Err(Unplayable("it is not a film or a song".into()));
            }
            Ok(reader)
        }
    }

    fn tracks(&self) -> usize {
        // SAFETY: it is there until `drop`.
        unsafe { AMediaExtractor_getTrackCount(self.extractor.as_ptr()) }
    }

    fn format(&self, track: usize) -> Option<MediaFormat> {
        // SAFETY: it is there until `drop`, and the format is for the one who asks.
        unsafe {
            let format = AMediaExtractor_getTrackFormat(self.extractor.as_ptr(), track);
            NonNull::new(format).map(|format| MediaFormat::from_ptr(format))
        }
    }

    fn select(&self, track: usize) {
        // SAFETY: it is there until `drop`.
        unsafe { AMediaExtractor_selectTrack(self.extractor.as_ptr(), track) };
    }

    fn unselect(&self, track: usize) {
        // SAFETY: it is there until `drop`.
        unsafe { AMediaExtractor_unselectTrack(self.extractor.as_ptr(), track) };
    }

    /// Whose turn it is, unless this is the end.
    fn track(&self) -> Option<usize> {
        // SAFETY: it is there until `drop`.
        let track = unsafe { AMediaExtractor_getSampleTrackIndex(self.extractor.as_ptr()) };
        usize::try_from(track).ok()
    }

    /// Copies what is next, and says how much it is.
    fn read(&self, to: &mut [u8]) -> Option<usize> {
        // SAFETY: it writes no more than there is room.
        let read = unsafe {
            AMediaExtractor_readSampleData(self.extractor.as_ptr(), to.as_mut_ptr(), to.len())
        };
        usize::try_from(read).ok()
    }

    fn time(&self) -> i64 {
        // SAFETY: it is there until `drop`.
        unsafe { AMediaExtractor_getSampleTime(self.extractor.as_ptr()) }
    }

    fn go_on(&self) {
        // SAFETY: it is there until `drop`.
        unsafe { AMediaExtractor_advance(self.extractor.as_ptr()) };
    }

    fn seek(&self, at_us: i64) -> Result<(), Unplayable> {
        let before = SeekMode::AMEDIAEXTRACTOR_SEEK_PREVIOUS_SYNC;
        // SAFETY: it is there until `drop`.
        let status = unsafe { AMediaExtractor_seekTo(self.extractor.as_ptr(), at_us, before) };
        if status == media_status_t::AMEDIA_OK {
            Ok(())
        } else {
            Err(Unplayable("nothing can be found in it".into()))
        }
    }
}

impl Drop for Reader {
    #[expect(unsafe_code, reason = "see above")]
    fn drop(&mut self) {
        // SAFETY: in this order nobody uses what is gone.
        unsafe {
            AMediaExtractor_delete(self.extractor.as_ptr());
            AMediaDataSource_delete(self.bytes.as_ptr());
            drop(Box::from_raw(self.shelf.as_ptr()));
        }
    }
}

/// Reads from a place, on a thread of the system. Less than nothing at the end, too.
#[expect(unsafe_code, reason = "C calls it")]
unsafe extern "C" fn read_at(
    shelf: *mut c_void,
    place: i64,
    to: *mut c_void,
    length: usize,
) -> isize {
    // SAFETY: it is what `Reader::open` gave, and lives longer than who calls this.
    let shelf = unsafe { &*shelf.cast::<Shelf>() };
    if length == 0 {
        return 0;
    }
    // SAFETY: there is this much room.
    let to = unsafe { slice::from_raw_parts_mut(to.cast::<u8>(), length) };
    let Ok(place) = u64::try_from(place) else {
        return -1;
    };
    let mut held = shelf.0.lock();
    let (source, next) = &mut *held;
    if place != *next {
        if source.length().is_none_or(|length| place >= length) {
            return -1;
        }
        source.seek(place);
        *next = place;
    }

    // It takes less than it asked for as the end.
    let mut read = 0;
    while read < length {
        match source.read(&mut to[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(_) => return -1,
        }
    }
    *next += read as u64;
    drop(held);
    if read == 0 {
        return -1;
    }
    read.cast_signed()
}

/// How long the file is, or less than nothing if nobody knows.
#[expect(unsafe_code, reason = "C calls it")]
unsafe extern "C" fn size(shelf: *mut c_void) -> isize {
    // SAFETY: see `read_at`.
    let shelf = unsafe { &*shelf.cast::<Shelf>() };
    let length = shelf.0.lock().0.length();
    length.map_or(-1, |length| isize::try_from(length).unwrap_or(isize::MAX))
}
