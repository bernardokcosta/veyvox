//! Sounds of the app: cues, a tone, and files.

use std::{fs::File, io::BufReader, io::Cursor, path::Path};

use anyhow::{Context as _, Result, bail, ensure};
use lewton::inside_ogg::OggStreamReader;
use veyvox_audio::{PIECE, RATE, StereoPiece, at_our_rate, mix::Source};
use veyvox_call::engine::{Clip, Cue, Playing};

/// Both sides of one moment.
type Frame = [f32; 2];

/// The longest file that is played, in seconds. The server takes no longer sounds.
const LONGEST: u32 = 60;

const TONE_HZ: f32 = 440.0;
const TONE_LEVEL: f32 = 0.15;
/// How long the tone gets louder, and how long it lasts, in samples.
const TONE_RISE: usize = RATE as usize / 50;
const TONE_LENGTH: usize = RATE as usize * 2 / 5;

const fn file_of(cue: Cue) -> &'static [u8] {
    macro_rules! sound {
        ($name:literal) => {
            include_bytes!(concat!("../../ui/assets/sounds/", $name, ".ogg"))
        };
    }
    match cue {
        Cue::CallCalling => sound!("call_calling"),
        Cue::CallRinging => sound!("call_ringing"),
        Cue::CameraOff => sound!("camera_off"),
        Cue::CameraOn => sound!("camera_on"),
        Cue::Deafen => sound!("deafen"),
        Cue::Disconnect => sound!("disconnect"),
        Cue::FilterOff => sound!("filter_off"),
        Cue::FilterOn => sound!("filter_on"),
        Cue::Message => sound!("message"),
        Cue::Mute => sound!("mute"),
        Cue::StreamEnded => sound!("stream_ended"),
        Cue::StreamStarted => sound!("stream_started"),
        Cue::StreamUserJoined => sound!("stream_user_joined"),
        Cue::StreamUserLeft => sound!("stream_user_left"),
        Cue::Undeafen => sound!("undeafen"),
        Cue::Unmute => sound!("unmute"),
        Cue::UserJoin => sound!("user_join"),
        Cue::UserLeave => sound!("user_leave"),
    }
}

/// Reads a sound, which takes some milliseconds.
pub(crate) fn read(clip: &Clip) -> Result<Vec<Frame>> {
    match clip {
        Clip::Cue(cue) => vorbis(file_of(*cue)),
        Clip::Tone => Ok(tone()),
        Clip::File(path) => wav(Path::new(path)),
    }
}

fn vorbis(file: &'static [u8]) -> Result<Vec<Frame>> {
    let mut reader = OggStreamReader::new(Cursor::new(file))?;
    let rate = reader.ident_hdr.audio_sample_rate;
    let channels = usize::from(reader.ident_hdr.audio_channels);
    let mut frames = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl()? {
        frames.extend(packet.chunks_exact(channels).map(|samples| {
            let part = |sample: i16| f32::from(sample) / 32_768.0;
            both(samples.iter().copied().map(part))
        }));
    }
    Ok(at_our_rate(frames, rate))
}

/// The first two channels, or the only one on both sides.
fn both(mut samples: impl Iterator<Item = f32>) -> Frame {
    let left = samples.next().unwrap_or_default();
    [left, samples.next().unwrap_or(left)]
}

fn wav(path: &Path) -> Result<Vec<Frame>> {
    let file = BufReader::new(File::open(path).context("cannot open it")?);
    let mut reader = hound::WavReader::new(file)?;
    let about = reader.spec();
    ensure!(
        reader.duration() <= LONGEST.saturating_mul(about.sample_rate),
        "it is too long"
    );
    let samples: Vec<f32> = match about.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            #[expect(clippy::cast_precision_loss, reason = "at most 24 bits are heard")]
            let full = (1_u64 << about.bits_per_sample.saturating_sub(1)) as f32;
            #[expect(clippy::cast_precision_loss, reason = "at most 24 bits are heard")]
            let part = |sample: i32| sample as f32 / full;
            let samples = reader.samples::<i32>();
            samples
                .map(|sample| sample.map(part))
                .collect::<Result<_, _>>()?
        }
    };
    if samples.iter().any(|sample| !sample.is_finite()) {
        bail!("it has samples that are no numbers");
    }
    let frames = samples.chunks_exact(about.channels.into());
    let frames = frames.map(|samples| both(samples.iter().copied()));
    Ok(at_our_rate(frames.collect(), about.sample_rate))
}

#[expect(clippy::cast_precision_loss, reason = "far fewer samples than 2^24")]
fn tone() -> Vec<Frame> {
    let turn = std::f32::consts::TAU * TONE_HZ / RATE as f32;
    let level = |index: usize| {
        if index < TONE_RISE {
            index as f32 / TONE_RISE as f32
        } else {
            (TONE_LENGTH - index) as f32 / (TONE_LENGTH - TONE_RISE) as f32
        }
    };
    (0..TONE_LENGTH)
        .map(|index| [(turn * index as f32).sin() * level(index) * TONE_LEVEL; 2])
        .collect()
}

/// A sound that is being played.
pub(crate) struct Played {
    pub(crate) id: u32,
    pub(crate) source: Source,
    frames: Vec<Frame>,
    next: usize,
    repeats: bool,
    /// Pieces until it is quiet, once nobody wants it any more.
    fades: Option<u8>,
}

/// A sound that ends early gets quiet in this many pieces.
const FADE: u8 = 6;

impl Played {
    pub(crate) fn new(playing: &Playing, frames: Vec<Frame>) -> Self {
        Self {
            id: playing.id,
            source: Source::clip(playing.volume),
            frames,
            next: 0,
            repeats: playing.repeats,
            fades: None,
        }
    }

    /// Ends it soon, without a click.
    pub(crate) fn hush(&mut self) {
        self.source.set_volume(0);
        self.fades.get_or_insert(FADE);
    }

    /// The next piece of it, or `None` if it is over.
    pub(crate) fn take(&mut self) -> Option<StereoPiece> {
        if let Some(left) = &mut self.fades {
            *left = left.checked_sub(1)?;
        }
        if self.next >= self.frames.len() {
            if !self.repeats || self.frames.is_empty() {
                return None;
            }
            self.next = 0;
        }

        let mut piece = [0.0; 2 * PIECE];
        for place in piece.as_chunks_mut::<2>().0 {
            if self.next >= self.frames.len() && self.repeats {
                self.next = 0;
            }
            let Some(frame) = self.frames.get(self.next) else {
                break;
            };
            *place = *frame;
            self.next += 1;
        }
        Some(piece)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn playing(repeats: bool) -> Playing {
        Playing {
            id: 1,
            clip: Clip::Tone,
            volume: 100,
            repeats,
            device: None,
        }
    }

    #[rstest]
    #[case(Cue::Message)]
    #[case(Cue::CallRinging)]
    #[case(Cue::UserJoin)]
    #[case(Cue::Mute)]
    fn cues_can_be_read_and_are_heard(#[case] cue: Cue) {
        let frames = read(&Clip::Cue(cue)).unwrap();
        assert!(frames.len() > RATE as usize / 10, "{}", frames.len());
        let loudest = frames
            .iter()
            .flatten()
            .fold(0.0, |a: f32, b| a.max(b.abs()));
        assert!(loudest > 0.05 && loudest <= 1.5, "{loudest}");
    }

    #[test]
    fn a_file_is_read_whatever_its_rate_and_channels() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        let about = hound::WavSpec {
            channels: 1,
            sample_rate: 24_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, about).unwrap();
        for _ in 0..24_000 {
            writer.write_sample(16_384_i16).unwrap();
        }
        writer.finalize().unwrap();

        let frames = read(&Clip::File(path.to_str().unwrap().to_owned())).unwrap();

        assert!(frames.len().abs_diff(48_000) < 4, "{}", frames.len());
        let [left, right] = frames[24_000];
        assert!((left - 0.5).abs() < 0.01 && (right - 0.5).abs() < 0.01);
    }

    #[test]
    fn what_is_no_sound_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        std::fs::write(&path, b"nothing").unwrap();
        assert!(read(&Clip::File(path.to_str().unwrap().to_owned())).is_err());
        assert!(read(&Clip::File("missing.wav".to_owned())).is_err());
    }

    #[test]
    fn a_sound_ends_and_one_that_repeats_does_not() {
        let frames = vec![[0.5; 2]; PIECE + 1];
        let mut once = Played::new(&playing(false), frames.clone());
        assert!(once.take().is_some());
        let rest = once.take().unwrap();
        assert_eq!((rest[0], rest[2]), (0.5, 0.0));
        assert!(once.take().is_none());

        let mut again = Played::new(&playing(true), frames);
        for _ in 0..10 {
            assert_eq!(again.take(), Some([0.5; 2 * PIECE]));
        }
        again.hush();
        assert!((0..20).any(|_| again.take().is_none()));
    }

    #[test]
    fn nothing_that_repeats_is_over() {
        assert!(Played::new(&playing(true), Vec::new()).take().is_none());
    }
}
