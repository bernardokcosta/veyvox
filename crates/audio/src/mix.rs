//! Adds everything that is heard at the same time.

use std::time::Duration;

use veyvox_voice::{Limiter, Ramp, gain};

use crate::StereoPiece;

/// How long a change of a volume takes, as in the web client.
const RAMP: Duration = Duration::from_millis(15);
/// How much louder everything is played, 3 dB. The web client does so too: voices arrive
/// quieter than other sound of a computer, and what gets too loud is limited.
const BOOST: f32 = 1.41;

/// What is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Voice,
    Share,
    Clip,
}

/// Something that is heard: one person, what is shared by one, or a sound of the app. It remembers how loud it
/// is, so that no change is a click.
#[derive(Debug, Clone)]
pub struct Source {
    gain: Ramp,
    volume: u16,
    kind: Kind,
}

impl Source {
    /// A voice with a volume in percent, at most 200.
    #[must_use]
    pub fn voice(volume: u16) -> Self {
        Self::new(volume, Kind::Voice)
    }

    /// What is heard on a shared screen: quieter while somebody speaks, if that is wanted.
    #[must_use]
    pub fn share(volume: u16) -> Self {
        Self::new(volume, Kind::Share)
    }

    /// A sound of the app. It is as loud as it says, also where nobody else is heard.
    #[must_use]
    pub fn clip(volume: u16) -> Self {
        Self {
            // It begins with silence of its own, and its first moment is what one hears best.
            gain: Ramp::new(gain(volume), RAMP),
            volume,
            kind: Kind::Clip,
        }
    }

    fn new(volume: u16, kind: Kind) -> Self {
        Self {
            // It may begin in the middle of a sound, which would click.
            gain: Ramp::new(0.0, RAMP),
            volume,
            kind,
        }
    }

    /// Goes to another volume in percent.
    pub fn set_volume(&mut self, percent: u16) {
        self.volume = percent;
    }
}

/// Adds pieces of sound to one that can be played.
///
/// For each piece, [`add`](Self::add) everything there is and [`take`](Self::take) the result.
/// Nothing of it allocates or waits.
#[derive(Debug, Clone)]
pub struct Mixer {
    sum: StereoPiece,
    limiter: Limiter,
    volume: u16,
    attenuation: u8,
    is_speaking: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(100)
    }
}

impl Mixer {
    /// A mixer that plays everything at this volume in percent, at most 200.
    #[must_use]
    pub const fn new(volume: u16) -> Self {
        Self {
            sum: [0.0; _],
            limiter: Limiter::new(),
            volume,
            attenuation: 0,
            is_speaking: false,
        }
    }

    /// How loud everything is, in percent. Nothing is heard at 0.
    pub fn set_volume(&mut self, percent: u16) {
        self.volume = percent;
    }

    /// How much quieter shares are while somebody speaks, in percent.
    pub fn set_attenuation(&mut self, percent: u8) {
        self.attenuation = percent.min(100);
    }

    /// Whether somebody speaks.
    pub fn set_speaking(&mut self, is_speaking: bool) {
        self.is_speaking = is_speaking;
    }

    /// Adds what is heard of a source.
    pub fn add(&mut self, source: &mut Source, piece: &StereoPiece) {
        let of_all = match source.kind {
            Kind::Clip => 1.0,
            Kind::Share if self.is_speaking => {
                gain(self.volume) * gain(100 - u16::from(self.attenuation))
            }
            Kind::Voice | Kind::Share => gain(self.volume),
        };
        source.gain.aim(of_all * gain(source.volume));

        let frames = piece.as_chunks::<2>().0;
        for (sum, frame) in self.sum.as_chunks_mut::<2>().0.iter_mut().zip(frames) {
            let gain = source.gain.next();
            sum[0] += frame[0] * gain;
            sum[1] += frame[1] * gain;
        }
    }

    /// Gives the sum of what was added, never above full scale, and begins the next one.
    pub fn take(&mut self, piece: &mut StereoPiece) {
        let sums = self.sum.as_chunks_mut::<2>().0;
        for (frame, sum) in piece.as_chunks_mut::<2>().0.iter_mut().zip(sums) {
            let sum = std::mem::take(sum).map(|sample| {
                // What is no number is not played: it can damage ears and speakers.
                if sample.is_finite() {
                    sample * BOOST
                } else {
                    0.0
                }
            });
            // Both sides together, or what is loud on one side would move to the other.
            let gain = self.limiter.next(sum[0].abs().max(sum[1].abs()));
            *frame = sum.map(|sample| sample * gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::PIECE;

    /// The last sample on the left after so many pieces in which every source has this one.
    fn heard(mixer: &mut Mixer, sources: &mut [(Source, f32)], pieces: usize) -> f32 {
        let mut out = [0.0; 2 * PIECE];
        for _ in 0..pieces {
            for (source, sample) in &mut *sources {
                mixer.add(source, &[*sample; 2 * PIECE]);
            }
            mixer.take(&mut out);
        }
        out[2 * PIECE - 2]
    }

    fn assert_close(heard: f32, expected: f32) {
        assert!((heard - expected).abs() < 1e-4, "{heard} is not {expected}");
    }

    #[rstest]
    #[case::as_they_are(100, 100, 0.1)]
    #[case::one_louder(100, 200, 0.2)]
    #[case::everything_quieter(50, 100, 0.05)]
    #[case::both(50, 200, 0.1)]
    #[case::nothing(0, 100, 0.0)]
    fn volumes_multiply(#[case] overall: u16, #[case] own: u16, #[case] sample: f32) {
        let mut sources = [(Source::voice(own), 0.1)];

        assert_close(
            heard(&mut Mixer::new(overall), &mut sources, 100),
            sample * BOOST,
        );
    }

    #[test]
    fn everything_is_added() {
        let mut sources = [
            (Source::voice(100), 0.1),
            (Source::voice(100), 0.2),
            (Source::share(100), -0.05),
        ];

        assert_close(
            heard(&mut Mixer::default(), &mut sources, 100),
            0.25 * BOOST,
        );
    }

    #[test]
    fn nothing_is_silence() {
        assert_close(heard(&mut Mixer::default(), &mut [], 1), 0.0);
    }

    #[test]
    fn shares_are_quieter_while_somebody_speaks_and_voices_are_not() {
        let mut mixer = Mixer::default();
        mixer.set_attenuation(75);
        let mut share = [(Source::share(100), 0.4)];
        let mut voice = [(Source::voice(100), 0.4)];
        assert_close(heard(&mut mixer, &mut share, 100), 0.4 * BOOST);

        mixer.set_speaking(true);
        assert_close(heard(&mut mixer, &mut share, 100), 0.1 * BOOST);
        assert_close(heard(&mut mixer, &mut voice, 100), 0.4 * BOOST);

        mixer.set_speaking(false);
        assert_close(heard(&mut mixer, &mut share, 100), 0.4 * BOOST);
    }

    #[test]
    fn a_change_goes_two_thirds_of_the_way_in_15_ms() {
        let mut mixer = Mixer::default();
        let mut sources = [(Source::voice(100), 0.1)];
        heard(&mut mixer, &mut sources, 100);
        sources[0].0.set_volume(0);

        // 20 ms, of which the web client says e^(-20/15).
        let left = heard(&mut mixer, &mut sources, 2) / (0.1 * BOOST);
        assert!((left - 0.2636).abs() < 1e-3, "{left}");
    }

    #[test]
    fn a_new_source_begins_silent() {
        let mut out = [0.0; 2 * PIECE];
        let mut mixer = Mixer::default();
        mixer.add(&mut Source::voice(100), &[0.5; 2 * PIECE]);
        mixer.take(&mut out);

        assert!(out[0] < 0.001, "{}", out[0]);
    }

    #[test]
    fn many_loud_voices_stay_below_full_scale() {
        let mut sources = vec![(Source::voice(200), 0.9); 10];
        let loudest = heard(&mut Mixer::new(200), &mut sources, 100);

        assert!(loudest > 0.95 && loudest <= 1.0, "{loudest}");
    }

    #[test]
    fn what_is_no_number_is_not_played() {
        let mut mixer = Mixer::default();
        let mut broken = [(Source::voice(100), f32::NAN)];
        assert_close(heard(&mut mixer, &mut broken, 1), 0.0);

        let mut sources = [(Source::voice(100), 0.1)];
        assert_close(heard(&mut mixer, &mut sources, 100), 0.1 * BOOST);
    }

    #[test]
    fn a_sound_of_the_app_is_heard_by_who_hears_nobody() {
        let mut mixer = Mixer::new(0);
        let mut sources = [(Source::voice(100), 0.1), (Source::clip(50), 0.2)];

        let heard = heard(&mut mixer, &mut sources, 20);

        assert!((heard - 0.1 * BOOST).abs() < 1e-3, "{heard}");
    }

    #[test]
    fn a_sound_of_the_app_begins_at_once() {
        let mut mixer = Mixer::default();
        let mut out = [0.0; 2 * PIECE];
        mixer.add(&mut Source::clip(100), &[0.2; 2 * PIECE]);
        mixer.take(&mut out);

        assert!((out[0] - 0.2 * BOOST).abs() < 1e-3, "{}", out[0]);
    }
}
