use std::time::Duration;

use crate::{
    PIECE,
    level::{SPEAKING, decibels, mean_square},
};

/// How many samples a level is measured over, 43 ms.
const WINDOW: usize = 2048;
/// Pieces from one look to the next, 50 ms.
const PIECES_PER_LOOK: u8 = 5;
/// How often a [`Judge`] is asked.
pub const LOOK_EVERY: Duration = Duration::from_millis(50);
/// How many looks somebody still speaks after they became quiet: gaps between words.
const HOLD: u8 = 5;

/// Knows how loud the last 43 ms were.
#[derive(Debug, Clone)]
pub struct Meter {
    recent: [f32; WINDOW],
    oldest: usize,
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

impl Meter {
    /// Has heard nothing yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            recent: [0.0; WINDOW],
            oldest: 0,
        }
    }

    /// Takes the next samples.
    pub fn hear(&mut self, samples: impl IntoIterator<Item = f32>) {
        for sample in samples {
            self.recent[self.oldest] = sample;
            self.oldest = (self.oldest + 1) % WINDOW;
        }
    }

    /// How loud they were, in dBFS.
    #[must_use]
    pub fn level(&self) -> f32 {
        decibels(mean_square(&self.recent))
    }
}

/// Tells speech from silence by levels that come [every 50 ms](LOOK_EVERY).
#[derive(Debug, Clone, Default)]
pub struct Judge {
    hold: u8,
}

impl Judge {
    /// Nobody speaks yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { hold: 0 }
    }

    /// Takes the next level, in dBFS, and tells whether somebody speaks.
    pub fn look(&mut self, level: f32) -> bool {
        if level > SPEAKING {
            self.hold = HOLD;
            return true;
        }
        let was_speaking = self.hold > 0;
        self.hold = self.hold.saturating_sub(1);
        was_speaking
    }
}

/// Knows whether somebody speaks.
///
/// Only for others: whether the own voice is one is up to the [`Gate`](super::Gate), so that
/// it is shown when it is heard.
#[derive(Debug, Clone, Default)]
pub struct Speech {
    meter: Meter,
    judge: Judge,
    heard: u8,
    is_speaking: bool,
}

impl Speech {
    /// Nobody speaks yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            meter: Meter::new(),
            judge: Judge::new(),
            heard: 0,
            is_speaking: false,
        }
    }

    /// Takes the next piece of a voice, and tells whether it speaks.
    pub fn hear(&mut self, piece: &[f32; PIECE]) -> bool {
        self.meter.hear(piece.iter().copied());
        self.look()
    }

    /// The same with two channels.
    pub fn hear_stereo(&mut self, piece: &[f32; 2 * PIECE]) -> bool {
        let frames = piece.as_chunks::<2>().0;
        self.meter.hear(
            frames
                .iter()
                .map(|[left, right]| f32::midpoint(*left, *right)),
        );
        self.look()
    }

    fn look(&mut self) -> bool {
        self.heard += 1;
        if self.heard < PIECES_PER_LOOK {
            return self.is_speaking;
        }

        self.heard = 0;
        self.is_speaking = self.judge.look(self.meter.level());
        self.is_speaking
    }

    /// Whether somebody speaks.
    #[must_use]
    pub const fn is_speaking(&self) -> bool {
        self.is_speaking
    }

    /// Forgets everything at once, for whoever is muted.
    pub fn stop(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::testing::tone_at;

    /// Whether somebody speaks after each of so many pieces.
    fn said(speech: &mut Speech, piece: &[f32; PIECE], count: usize) -> Vec<bool> {
        (0..count).map(|_| speech.hear(piece)).collect()
    }

    #[rstest]
    #[case::silence(-100.0)]
    #[case::a_voice(-30.0)]
    #[case::a_quiet_voice(-60.0)]
    fn a_level_is_measured_over_its_window(#[case] level: f32) {
        let mut meter = Meter::new();
        meter.hear(tone_at(level, 4800));

        assert!((meter.level() - level).abs() < 0.2, "{}", meter.level());
    }

    #[rstest]
    #[case::louder_than_the_limit(-46.0, true)]
    #[case::quieter(-54.0, false)]
    fn whoever_is_loud_enough_speaks(#[case] level: f32, #[case] speaks: bool) {
        let mut speech = Speech::new();
        let sound = tone_at(level, 20 * PIECE);
        for piece in sound.as_chunks::<PIECE>().0 {
            speech.hear(piece);
        }

        assert_eq!(speech.is_speaking(), speaks);
    }

    #[test]
    fn five_looks_pass_before_somebody_stopped() {
        let mut speech = Speech::new();
        assert_eq!(
            said(&mut speech, &[0.1; PIECE], 5),
            [false, false, false, false, true]
        );

        // Five looks in which it is held, and the pieces until the sixth.
        let after = said(&mut speech, &[0.0; PIECE], 40);
        assert_eq!(
            after.iter().take_while(|&&speaks| speaks).count(),
            5 * 5 + 4
        );
        assert!(!speech.is_speaking());
    }

    #[test]
    fn whoever_is_muted_stops_at_once() {
        let mut speech = Speech::new();
        said(&mut speech, &[0.1; PIECE], 5);
        speech.stop();

        assert!(!speech.is_speaking());
        assert_eq!(said(&mut speech, &[0.0; PIECE], 5), [false; 5]);
    }

    #[test]
    fn both_channels_count() {
        let mut speech = Speech::new();
        let mut piece = [0.0; 2 * PIECE];
        for frame in piece.as_chunks_mut::<2>().0 {
            frame[1] = 0.1;
        }
        for _ in 0..5 {
            speech.hear_stereo(&piece);
        }

        assert!(speech.is_speaking());
    }
}
