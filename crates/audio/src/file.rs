//! Sounds in files of any kind that somebody chose. Nothing about them can be trusted.

use std::io::Cursor;

use symphonia::core::{
    codecs::{
        audio::{AudioDecoder, AudioDecoderOptions},
        registry::CodecRegistry,
    },
    errors::Error,
    formats::{FormatOptions, TrackType, probe::Hint},
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
};

use crate::{RATE, resample::Resampler};

/// Rates that a sound for people can have.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=384_000;
const MOST_CHANNELS: usize = 8;

/// Why there is no sound.
#[derive(Debug, thiserror::Error)]
pub enum NoSound {
    /// It is none that can be played here.
    #[error("the file has no sound that can be read: {0}")]
    Unknown(String),
    /// It takes more memory than it may.
    #[error("the sound is too long")]
    TooLong,
}

#[expect(clippy::needless_pass_by_value, reason = "errors are handed on to it")]
fn unknown(error: impl ToString) -> NoSound {
    NoSound::Unknown(error.to_string())
}

/// Every sample of a sound with one channel at [`RATE`]. It can have at most `most` samples
/// over all channels before they become one.
///
/// What is broken in between is left out, as a player would do it.
///
/// # Errors
///
/// [`NoSound`] if it cannot be read or is too long.
pub fn read(file: Vec<u8>, most: usize) -> Result<Vec<f32>, NoSound> {
    let source = MediaSourceStream::new(
        Box::new(Cursor::new(file)),
        MediaSourceStreamOptions::default(),
    );
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(unknown)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| unknown("it has no sound"))?;
    let id = track.id;
    let mut decoder = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(|| unknown("it does not say how it is written"))
        .and_then(|params| {
            decoders()
                .make_audio_decoder(params, &AudioDecoderOptions::default())
                .map_err(unknown)
        })?;

    let mut together = Together::new(most);
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            // The next piece of a chain would be another sound.
            Ok(None) | Err(Error::ResetRequired) => break,
            // A file that was cut off has everything before that.
            Err(Error::IoError(_)) if !together.is_empty() => break,
            Err(error) => return Err(unknown(error)),
        };
        if packet.track_id != id {
            continue;
        }
        match hear(&mut *decoder, &packet, &mut together) {
            Ok(()) | Err(NoSound::Unknown(_)) => {}
            Err(NoSound::TooLong) => return Err(NoSound::TooLong),
        }
    }
    let samples = together.finish();
    if samples.is_empty() {
        return Err(unknown("nothing of it can be read"));
    }
    Ok(samples)
}

fn hear(
    decoder: &mut dyn AudioDecoder,
    packet: &symphonia::core::packet::Packet,
    together: &mut Together,
) -> Result<(), NoSound> {
    let heard = decoder.decode(packet).map_err(unknown)?;
    let spec = heard.spec();
    let (rate, channels) = (spec.rate(), spec.channels().count());
    let mut samples = Vec::new();
    heard.copy_to_vec_interleaved::<f32>(&mut samples);
    together.add(&samples, channels, rate)
}

fn decoders() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<symphonia_opus::OpusDecoder>();
    registry
}

/// Makes one channel at our rate out of what comes.
struct Together {
    /// How many samples may still come.
    room: usize,
    rate: u32,
    resampler: Option<Resampler<1>>,
    /// How many new samples are only the way through the filter.
    early: u64,
    done: Vec<f32>,
}

impl Together {
    const fn new(room: usize) -> Self {
        Self {
            room,
            rate: 0,
            resampler: None,
            early: 0,
            done: Vec::new(),
        }
    }

    const fn is_empty(&self) -> bool {
        self.done.is_empty()
    }

    fn add(&mut self, samples: &[f32], channels: usize, rate: u32) -> Result<(), NoSound> {
        if !(1..=MOST_CHANNELS).contains(&channels) || !RATES.contains(&rate) {
            return Err(unknown("it is not made for people"));
        }
        // Also counted as they will be: a low rate becomes a lot more.
        let count = samples.len() as u64 * u64::from(RATE.max(rate)) / u64::from(rate);
        self.room = usize::try_from(count)
            .ok()
            .and_then(|count| self.room.checked_sub(count))
            .ok_or(NoSound::TooLong)?;
        if self.rate != rate {
            self.flush();
            self.rate = rate;
            if rate != RATE {
                let resampler = Resampler::new(rate, RATE);
                self.early = resampler.delay() as u64 * u64::from(RATE) / u64::from(rate);
                self.resampler = Some(resampler);
            }
        }
        #[expect(clippy::cast_precision_loss, reason = "they are few")]
        let share = 1.0 / channels as f32;
        for frame in samples.chunks_exact(channels) {
            let sample = frame.iter().sum::<f32>() * share;
            self.push(if sample.is_finite() { sample } else { 0.0 });
        }
        Ok(())
    }

    fn push(&mut self, sample: f32) {
        let Some(resampler) = &mut self.resampler else {
            self.done.push(sample);
            return;
        };
        resampler.push([sample]);
        while let Some([sample]) = resampler.take() {
            if self.early > 0 {
                self.early -= 1;
            } else {
                self.done.push(sample);
            }
        }
    }

    /// Takes out what is still on its way through the filter.
    fn flush(&mut self) {
        let delay = self.resampler.as_ref().map_or(0, Resampler::delay);
        for _ in 0..delay {
            self.push(0.0);
        }
        self.resampler = None;
    }

    fn finish(mut self) -> Vec<f32> {
        self.flush();
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLENTY: usize = 10_000_000;

    /// A WAV file with a tone on the left and nothing on the right.
    fn wav(rate: u32, frames: u32) -> Vec<u8> {
        let size = frames * 4;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + size).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(2_u16.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * 4).to_le_bytes());
        file.extend(4_u16.to_le_bytes());
        file.extend(16_u16.to_le_bytes());
        file.extend(b"data");
        file.extend(size.to_le_bytes());
        for at in 0..frames {
            #[expect(clippy::cast_precision_loss, reason = "both are small")]
            let angle = at as f32 / rate as f32 * 440.0 * std::f32::consts::TAU;
            #[expect(clippy::cast_possible_truncation, reason = "it is in range")]
            let left = (angle.sin() * 16_384.0) as i16;
            file.extend(left.to_le_bytes());
            file.extend(0_i16.to_le_bytes());
        }
        file
    }

    fn loudest(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |most, it| most.max(it.abs()))
    }

    #[test]
    fn two_channels_become_one_at_our_rate() {
        let samples = read(wav(44_100, 44_100), PLENTY).unwrap();

        assert!(samples.len().abs_diff(48_000) < 4, "{}", samples.len());
        assert!((loudest(&samples) - 0.25).abs() < 0.01);
    }

    #[test]
    fn a_sound_at_our_rate_stays_as_it_is() {
        assert_eq!(read(wav(48_000, 480), PLENTY).unwrap().len(), 480);
    }

    #[test]
    fn an_ogg_file_is_read_as_well() {
        let file = include_bytes!("../../../packages/web/public/sounds/mute.ogg");
        let samples = read(file.to_vec(), PLENTY).unwrap();

        assert!(samples.len() > 1_000);
        assert!(loudest(&samples) > 0.01);
    }

    #[test]
    fn what_is_too_long_is_not_kept_in_memory() {
        assert!(matches!(
            read(wav(48_000, 48_000), 50_000),
            Err(NoSound::TooLong)
        ));
        // With a low rate it is short in the file only.
        assert!(matches!(
            read(wav(8_000, 8_000), 50_000),
            Err(NoSound::TooLong)
        ));
    }

    #[test]
    fn what_is_no_sound_is_refused() {
        assert!(read(b"<html></html>".to_vec(), PLENTY).is_err());
        assert!(read(Vec::new(), PLENTY).is_err());
        assert!(read(wav(48_000, 0), PLENTY).is_err());
    }
}
