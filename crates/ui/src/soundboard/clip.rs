//! A sound as the server takes it: one channel, 16 bits, and nothing but a plain header.

use std::{ops::Range, rc::Rc};

use veyvox_protocol::soundboard::{MAX_SOUND, MIN_SOUND_SECONDS, SOUND_RATE};

use super::trim::Selection;

/// What stands before the samples in a file.
const HEADER: usize = 44;
const RATE: f64 = SOUND_RATE as f64;
/// How many samples a cut gets louder and quieter over, so that it does not click.
const FADE: usize = 240;
/// How many samples of a part are looked at to say how loud it is.
const LOOKED_AT: usize = 100;

/// Every moment of a sound that somebody chose, with [`SOUND_RATE`] of them a second.
#[derive(Clone)]
pub(super) struct Clip(Rc<[f32]>);

impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Clip {
    /// Nothing if it is too short for a sound.
    pub(super) fn new(samples: Rc<[f32]>) -> Option<Self> {
        let clip = Self(samples);
        (clip.seconds() >= MIN_SOUND_SECONDS).then_some(clip)
    }

    #[expect(clippy::cast_precision_loss, reason = "no sound is that long")]
    pub(super) fn seconds(&self) -> f64 {
        self.0.len() as f64 / RATE
    }

    /// The samples of a selection, or nothing if no sound can be made of it. Counted in
    /// samples: two times that look right can be one too far apart.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "both are checked, and no sound is that long"
    )]
    pub(super) fn part(&self, selection: Selection) -> Option<Range<usize>> {
        let Selection { start, end } = selection;
        let is_inside = start >= 0.0 && end <= self.seconds() && end - start > 0.0;
        if !is_inside {
            return None;
        }
        let from = (start * RATE).round() as usize;
        let length = ((end - start) * RATE).round() as usize;
        let to = (from + length).min(self.0.len());
        let from = to - length;
        #[expect(clippy::cast_precision_loss, reason = "no sound is that long")]
        let is_enough = length as f64 >= MIN_SOUND_SECONDS * RATE;
        let fits = (length * 2 + HEADER) as u64 <= MAX_SOUND;
        (is_enough && fits).then_some(from..to)
    }

    /// How loud each of `count` parts of the same length is at most, from 0 to 1.
    pub(super) fn peaks(&self, count: usize) -> Vec<f32> {
        let all = self.0.len();
        (0..count)
            .map(|part| {
                let part = &self.0[part * all / count..(part + 1) * all / count];
                let step = (part.len() / LOOKED_AT).max(1);
                part.iter()
                    .step_by(step)
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
            })
            .collect()
    }

    /// A WAV file of a part, so many times as loud. What gets too loud is cut off.
    pub(super) fn to_wav(&self, part: Range<usize>, volume: f32) -> Vec<u8> {
        let samples = &self.0[part];
        let bytes = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
        let mut file = Vec::with_capacity(HEADER + samples.len() * 2);
        file.extend(b"RIFF");
        file.extend(bytes.saturating_add(36).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(SOUND_RATE.to_le_bytes());
        file.extend((SOUND_RATE * 2).to_le_bytes());
        file.extend(2_u16.to_le_bytes());
        file.extend(16_u16.to_le_bytes());
        file.extend(b"data");
        file.extend(bytes.to_le_bytes());

        let fade = FADE.min(samples.len() / 2);
        let last = samples.len().saturating_sub(1);
        for (at, sample) in samples.iter().enumerate() {
            let near = at.min(last - at);
            #[expect(clippy::cast_precision_loss, reason = "both are small")]
            let envelope = if near < fade {
                near as f32 / fade as f32
            } else {
                1.0
            };
            file.extend(to_i16(sample * volume * envelope).to_le_bytes());
        }
        file
    }
}

#[expect(clippy::cast_possible_truncation, reason = "it is in range")]
fn to_i16(sample: f32) -> i16 {
    let sample = sample.clamp(-1.0, 1.0);
    let most = if sample < 0.0 { 32_768.0 } else { 32_767.0 };
    (sample * most).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(samples: Vec<f32>) -> Clip {
        Clip::new(samples.into()).unwrap()
    }

    fn second() -> Clip {
        clip(vec![0.5; 48_000])
    }

    fn sample(file: &[u8], at: usize) -> i16 {
        let from = HEADER + at * 2;
        i16::from_le_bytes([file[from], file[from + 1]])
    }

    #[test]
    fn what_is_too_short_is_no_sound() {
        assert!(Clip::new(vec![0.0; 4_799].into()).is_none());
        assert!(Clip::new(vec![0.0; 4_800].into()).is_some());
    }

    #[test]
    fn a_selection_is_counted_in_samples() {
        let part = |start, end| second().part(Selection { start, end });

        assert_eq!(part(0.25, 0.75), Some(12_000..36_000));
        assert_eq!(part(0.0, 1.0), Some(0..48_000));
        // The difference of the two is a little less than a tenth.
        assert_eq!(part(0.2, 0.3), Some(9_600..14_400));
        assert_eq!(part(0.2, 0.29), None);
        assert_eq!(part(0.5, 1.1), None);
        assert_eq!(part(0.5, f64::NAN), None);
    }

    #[test]
    fn a_file_has_the_plain_header_that_the_server_wants() {
        let file = second().to_wav(0..4_800, 1.0);

        assert_eq!(file.len(), HEADER + 9_600);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(file[4..8], (9_600_u32 + 36).to_le_bytes());
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(file[24..28], 48_000_u32.to_le_bytes());
        assert_eq!(file[40..44], 9_600_u32.to_le_bytes());
    }

    #[test]
    fn a_cut_does_not_click_and_too_loud_is_cut_off() {
        let file = second().to_wav(0..4_800, 1.0);
        assert_eq!((sample(&file, 0), sample(&file, 4_799)), (0, 0));
        assert_eq!(sample(&file, 2_400), 16_384);

        let loud = second().to_wav(0..4_800, 3.0);
        assert_eq!(sample(&loud, 2_400), i16::MAX);
    }

    #[test]
    fn the_loudest_moment_of_each_part_counts() {
        let mut samples = vec![0.1; 4_800];
        samples[4_000] = -0.9;

        assert_eq!(
            clip(samples)
                .peaks(48)
                .into_iter()
                .filter(|it| *it > 0.8)
                .count(),
            1
        );
    }
}
