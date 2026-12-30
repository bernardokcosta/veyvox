//! Matroska, and `WebM`, which is a part of it.

use std::io::{Read, Seek};

use matroska_demuxer::{Frame, MatroskaFile, TrackEntry, TrackType};
use mp4_atom::Codec;

use crate::{Film, Piece, Problem, Track, Turned, sound};

/// How every such file begins.
const MARK: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];
/// Times of pictures are in microseconds here.
const RATE: u32 = 1_000_000;
/// How many samples a packet of AAC has.
const AAC_LENGTH: u32 = 1024;
/// These files only know milliseconds, and nothing for packets that are stored together.
/// Sound that is no further from where it should be than this part of a second is in order.
const NOTICED: i64 = 10;

pub(crate) fn is_one(head: &[u8]) -> bool {
    head.starts_with(&MARK)
}

/// Sound, and how to count it.
struct Sound {
    number: u64,
    codec: Codec,
    rate: u32,
    is_opus: bool,
    /// What was put before its beginning, in nanoseconds.
    delay: u64,
    pieces: Vec<Piece>,
    /// Where the next piece begins.
    next: i64,
}

impl Sound {
    fn new(track: &TrackEntry) -> Option<Self> {
        let about = track.audio()?;
        let config = track.codec_private()?;
        let (codec, rate, is_opus) = match track.codec_id() {
            "A_OPUS" => (sound::opus(config)?, sound::OPUS_RATE, true),
            kind if kind == "A_AAC" || kind.starts_with("A_AAC/") => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "it is one of a few numbers below 100000"
                )]
                let rate = about.sampling_frequency() as u32;
                let channels = u16::try_from(about.channels().get()).ok()?;
                (sound::aac(config, channels, rate), rate, false)
            }
            _ => return None,
        };
        (rate > 0).then_some(Self {
            number: track.track_number().get(),
            codec,
            rate,
            is_opus,
            delay: track.codec_delay().unwrap_or(0),
            pieces: Vec::new(),
            next: 0,
        })
    }

    /// Puts a packet after the others. `at_ns` is when the file says it is heard.
    fn add(&mut self, packet: &[u8], at_ns: i64, kept: &mut Vec<u8>) -> Option<()> {
        let said = at_ns - i64::try_from(self.delay).ok()?;
        let said = i128::from(said) * i128::from(self.rate) / 1_000_000_000;
        let said = i64::try_from(said).ok()?;
        let is_first = self.pieces.is_empty();
        if is_first || said - self.next > i64::from(self.rate) / NOTICED {
            self.next = said;
        }
        self.pieces.push(Piece {
            place: kept.len() as u64,
            length: u32::try_from(packet.len()).ok()?,
            at: self.next,
            is_key: true,
        });
        kept.extend_from_slice(packet);
        let length = if self.is_opus {
            sound::opus_length(packet)?
        } else {
            AAC_LENGTH
        };
        self.next += i64::from(length);
        Some(())
    }
}

/// Reads the whole file: what is where is not written down anywhere else. The sound is kept.
pub(crate) fn read(source: impl Read + Seek) -> Result<Film, Problem> {
    let mut file = MatroskaFile::open(source)?;
    let first = |kind| {
        let mut tracks = file.tracks().iter();
        tracks.find(|track| track.track_type() == kind)
    };
    let pictures = first(TrackType::Video).ok_or(Problem::Unknown("it has no pictures"))?;
    let pictures = pictures.track_number().get();
    let mut sound = match first(TrackType::Audio) {
        Some(track) => Some(
            Sound::new(track)
                .ok_or(Problem::Unknown("its sound is of a kind that few can play"))?,
        ),
        None => None,
    };

    let scale = i64::try_from(file.info().timestamp_scale().get()).unwrap_or(i64::MAX);
    let (mut seen, mut kept) = (Vec::new(), Vec::new());
    let mut frame = Frame::default();
    while file.next_frame(&mut frame)? {
        let at_ns = i64::try_from(frame.timestamp).unwrap_or(i64::MAX);
        let at_ns = at_ns.saturating_mul(scale);
        if frame.track == pictures {
            seen.push(Piece {
                place: 0,
                length: u32::try_from(frame.data.len()).unwrap_or(u32::MAX),
                at: at_ns / 1_000,
                is_key: frame.is_keyframe.unwrap_or(false),
            });
        } else if let Some(sound) = &mut sound
            && sound.number == frame.track
        {
            let added = sound.add(&frame.data, at_ns, &mut kept);
            added.ok_or(Problem::Unknown("its sound is broken"))?;
        }
    }
    Ok(Film {
        pictures: Track {
            codec: Codec::Unknown(b"none".into(), Vec::new()),
            rate: RATE,
            pieces: seen,
        },
        turned: Turned::default(),
        sound: sound.map(|sound| Track {
            codec: sound.codec,
            rate: sound.rate,
            pieces: sound.pieces,
        }),
        kept: Some(kept),
    })
}
