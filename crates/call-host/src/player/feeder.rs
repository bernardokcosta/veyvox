//! Makes what a file brings fit together: sound without gaps, at the speed that is wanted,
//! and nothing from before the place where it begins.

use veyvox_audio::{RATE, Tempo, ToStereo};

use super::reel::Sound;

/// A gap or an overlap shorter than this is only how a file counts.
const NOTICED_US: i64 = 60_000;

/// Puts the parts of a film in order after a jump. `P` is a picture.
pub(super) struct Feeder<P> {
    /// Where it begins.
    start_us: i64,
    percent: u16,
    /// `None` until the first sound says how it is made.
    stereo: Option<ToStereo>,
    tempo: Tempo,
    /// Up to where there is sound.
    heard_us: i64,
    /// The last picture from before the beginning. It is seen until the next one.
    held: Option<(i64, P)>,
}

impl<P> Feeder<P> {
    pub(super) fn new(start_us: i64, percent: u16) -> Self {
        Self {
            start_us,
            percent,
            stereo: None,
            tempo: Tempo::new(percent),
            heard_us: start_us,
            held: None,
        }
    }

    /// Pictures to show, each from its time on.
    pub(super) fn picture(&mut self, at_us: i64, picture: P) -> impl Iterator<Item = (i64, P)> {
        let (before, now) = if at_us <= self.start_us {
            self.held = Some((at_us, picture));
            (None, None)
        } else {
            (self.held.take(), Some((at_us, picture)))
        };
        before.into_iter().chain(now)
    }

    /// What is left when there is no more.
    pub(super) const fn end(&mut self) -> Option<(i64, P)> {
        self.held.take()
    }

    /// Sound to play, each part from its time on.
    pub(super) fn sound(
        &mut self,
        at_us: i64,
        rate: u32,
        channels: usize,
        samples: &[f32],
    ) -> Vec<(i64, Sound)> {
        if channels == 0 || rate == 0 {
            return Vec::new();
        }
        let mut sounds = Vec::new();
        let missing = at_us - self.heard_us;
        let mut samples = samples;
        let mut at_us = at_us;
        if missing > NOTICED_US {
            sounds.extend(self.silence_until(at_us));
        } else if missing < -NOTICED_US || (missing < 0 && self.stereo.is_none()) {
            let frames = usize::try_from(-missing * i64::from(rate) / 1_000_000).unwrap_or(0);
            samples = samples.get(frames * channels..).unwrap_or_default();
            at_us = self.heard_us;
        }
        if samples.is_empty() {
            return sounds;
        }

        if !self
            .stereo
            .as_ref()
            .is_some_and(|it| it.is_for(rate, channels))
        {
            self.stereo = ToStereo::new(rate, channels);
        }
        let Some(stereo) = &mut self.stereo else {
            return sounds;
        };
        let (mut frames, mut played) = (Vec::new(), Vec::new());
        stereo.push(samples, &mut frames);
        self.tempo.push(&frames, &mut played);
        if !played.is_empty() {
            sounds.push((self.heard_us.min(at_us), Sound::Frames(played)));
        }
        let length = i64::try_from(samples.len() / channels).unwrap_or(0);
        self.heard_us = at_us + length * 1_000_000 / i64::from(rate);
        sounds
    }

    /// Nothing is heard up to there.
    pub(super) fn silence_until(&mut self, at_us: i64) -> Option<(i64, Sound)> {
        let from = self.heard_us;
        let missing = at_us - from;
        if missing <= 0 {
            return None;
        }
        self.heard_us = at_us;
        // The next sound has nothing to do with the last one.
        self.stereo = None;
        self.tempo = Tempo::new(self.percent);
        let frames = i128::from(missing) * i128::from(RATE) * 100
            / (1_000_000 * i128::from(self.percent.max(1)));
        let frames = usize::try_from(frames).unwrap_or(0);
        Some((from, Sound::Silence(frames)))
    }

    /// Up to where there is sound.
    pub(super) const fn heard_us(&self) -> i64 {
        self.heard_us
    }
}

#[cfg(test)]
mod tests {
    use super::{super::reel::frames_to_us, *};

    const MS: i64 = 1_000;

    /// How long some sound is in the film.
    fn length_us(sound: &Sound, percent: u16) -> i64 {
        frames_to_us(sound.length(), percent)
    }

    fn samples(ms: usize) -> Vec<f32> {
        vec![0.5; ms * RATE as usize / 1_000]
    }

    fn numbers(pictures: impl Iterator<Item = (i64, u32)>) -> Vec<u32> {
        pictures.map(|(_, number)| number).collect()
    }

    #[test]
    fn the_picture_that_is_seen_at_the_beginning_comes_first() {
        let mut feeder = Feeder::new(100 * MS, 100);
        assert_eq!(numbers(feeder.picture(0, 0)), [0_u32; 0]);
        assert_eq!(numbers(feeder.picture(80 * MS, 1)), [0_u32; 0]);
        assert_eq!(numbers(feeder.picture(120 * MS, 2)), [1, 2]);
        assert_eq!(numbers(feeder.picture(160 * MS, 3)), [3]);
        assert_eq!(feeder.end(), None);
    }

    #[test]
    fn a_film_that_ends_before_the_beginning_shows_its_last_picture() {
        let mut feeder = Feeder::new(100 * MS, 100);
        assert_eq!(numbers(feeder.picture(80 * MS, 1)), [0_u32; 0]);
        assert_eq!(feeder.end(), Some((80 * MS, 1)));
    }

    #[test]
    fn sound_from_before_the_beginning_is_cut_off() {
        let mut feeder = Feeder::<()>::new(100 * MS, 100);
        assert!(feeder.sound(0, RATE, 1, &samples(50)).is_empty());
        let sounds = feeder.sound(80 * MS, RATE, 1, &samples(50));
        let [(at_us, sound)] = &sounds[..] else {
            panic!("it is one piece")
        };
        assert_eq!((*at_us, length_us(sound, 100)), (100 * MS, 30 * MS));
        assert_eq!(feeder.heard_us(), 130 * MS);
    }

    #[test]
    fn a_gap_is_silent_and_small_ones_are_none() {
        let mut feeder = Feeder::<()>::new(0, 100);
        feeder.sound(0, RATE, 1, &samples(100));
        let close = feeder.sound(110 * MS, RATE, 1, &samples(90));
        assert_eq!(close.len(), 1);

        let far = feeder.sound(500 * MS, RATE, 1, &samples(100));
        let [
            (from, silence @ Sound::Silence(_)),
            (at_us, Sound::Frames(_)),
        ] = &far[..]
        else {
            panic!("there is a silence and a sound")
        };
        assert_eq!(*from, 200 * MS);
        assert_eq!(length_us(silence, 100), 300 * MS);
        assert_eq!(*at_us, 500 * MS);
    }

    #[test]
    fn what_comes_twice_is_heard_once() {
        let mut feeder = Feeder::<()>::new(0, 100);
        feeder.sound(0, RATE, 1, &samples(200));
        let again = feeder.sound(100 * MS, RATE, 1, &samples(200));
        assert_eq!(length_us(&again[0].1, 100), 100 * MS);
    }

    #[test]
    fn a_silence_is_as_much_shorter_as_the_film_is_faster() {
        let mut feeder = Feeder::<()>::new(0, 200);
        let (_, silence) = feeder.silence_until(400 * MS).unwrap();
        assert_eq!(silence.length(), 200 * RATE as usize / 1_000);
        assert!(feeder.silence_until(300 * MS).is_none());
    }

    #[test]
    fn a_stream_that_changes_in_the_middle_goes_on() {
        let mut feeder = Feeder::<()>::new(0, 100);
        feeder.sound(0, RATE, 1, &samples(100));
        let sounds = feeder.sound(100 * MS, 44_100, 2, &vec![0.5; 8_820]);
        assert_eq!(sounds.len(), 1);
        assert_eq!(feeder.heard_us(), 200 * MS);
    }
}
