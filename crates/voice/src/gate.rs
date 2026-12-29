use std::time::Duration;

use crate::{
    RATE,
    level::{QUIETEST, SPEAKING, decibels, mean_square},
};

/// How fast the measured level follows the sound.
const ENVELOPE: Duration = Duration::from_millis(10);
/// How long the gate stays open after the voice was last loud enough: gaps between words.
const HOLD: Duration = Duration::from_millis(300);
/// How long it takes to open.
const ATTACK: Duration = Duration::from_millis(5);
/// How long it takes to close.
const RELEASE: Duration = Duration::from_millis(50);
/// How often the level is told.
const REPORT: Duration = Duration::from_millis(32);

/// How many samples are looked at at once, at most. They fit into a piece.
const BLOCK: usize = 120;

/// What a [`Gate`] does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateSetup {
    /// What is louder is a voice, in dBFS from −100 to 0.
    pub threshold: f32,
    /// Whether nothing gets through while there is no voice. Otherwise the gate only knows
    /// whether somebody speaks.
    pub mutes: bool,
}

impl Default for GateSetup {
    /// Lets everything through and knows who speaks.
    fn default() -> Self {
        Self {
            threshold: SPEAKING,
            mutes: false,
        }
    }
}

impl GateSetup {
    /// The threshold in whole decibels, within its range.
    fn threshold(self) -> f64 {
        if self.threshold.is_finite() {
            // Halves go up, also those below zero, like in the web client.
            f64::from((self.threshold + 0.5).floor().clamp(QUIETEST, 0.0))
        } else {
            f64::from(SPEAKING)
        }
    }
}

/// How loud a microphone is, to show it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// The loudest since the last one, in dBFS.
    pub decibels: f32,
    /// Whether somebody speaks: whether the gate is open, or would be.
    pub is_voice: bool,
}

/// Lets a microphone through only while somebody speaks.
#[derive(Debug, Clone)]
pub struct Gate {
    threshold: f64,
    mutes: bool,
    envelope: f64,
    hold: usize,
    gain: f64,
    loudest: f64,
    since_report: usize,
}

impl Gate {
    /// A gate that mutes begins closed.
    #[must_use]
    pub fn new(setup: GateSetup) -> Self {
        let mut gate = Self {
            threshold: 0.0,
            mutes: false,
            envelope: 0.0,
            hold: 0,
            gain: if setup.mutes { 0.0 } else { 1.0 },
            loudest: 0.0,
            since_report: 0,
        };
        gate.set(setup);
        gate
    }

    /// Does something else from now on.
    pub fn set(&mut self, setup: GateSetup) {
        self.threshold = 10.0_f64.powf(setup.threshold() / 10.0);
        self.mutes = setup.mutes;
    }

    /// Whether somebody speaks, also shortly after.
    #[must_use]
    pub const fn is_voice(&self) -> bool {
        self.hold > 0
    }

    /// Changes samples, however many there are. Every 32 ms, as closely as they allow, there
    /// is a level to show.
    pub fn process(&mut self, samples: &mut [f32]) -> Option<Level> {
        let mut level = None;
        for block in samples.chunks_mut(BLOCK) {
            self.measure(block);
            self.pass(block);
            level = self.report(block.len()).or(level);
        }
        level
    }

    fn measure(&mut self, block: &[f32]) {
        let now = mean_square(block);
        // One sample that is no number would close the gate for good.
        if now.is_finite() {
            self.envelope -=
                (-seconds(block.len()) / ENVELOPE.as_secs_f64()).exp_m1() * (now - self.envelope);
        }
        self.hold = if self.envelope > self.threshold {
            samples(HOLD)
        } else {
            self.hold.saturating_sub(block.len())
        };
    }

    fn pass(&mut self, block: &mut [f32]) {
        let goal = if !self.mutes || self.is_voice() {
            1.0
        } else {
            0.0
        };
        for sample in block {
            if self.gain < goal {
                self.gain = (self.gain + 1.0 / (ATTACK.as_secs_f64() * f64::from(RATE))).min(goal);
            } else if self.gain > goal {
                self.gain = (self.gain - 1.0 / (RELEASE.as_secs_f64() * f64::from(RATE))).max(goal);
            }
            #[expect(clippy::cast_possible_truncation, reason = "never larger than it was")]
            let quieter = (f64::from(*sample) * self.gain) as f32;
            *sample = quieter;
        }
    }

    fn report(&mut self, count: usize) -> Option<Level> {
        self.loudest = self.loudest.max(self.envelope);
        self.since_report += count;
        if self.since_report < samples(REPORT) {
            return None;
        }

        let level = Level {
            decibels: decibels(self.loudest),
            is_voice: self.is_voice(),
        };
        self.loudest = 0.0;
        self.since_report = 0;
        Some(level)
    }
}

/// How many samples fit into a time of whole milliseconds.
const fn samples(time: Duration) -> usize {
    (time.subsec_millis() * (RATE / 1000)) as usize
}

/// How long so many samples are.
#[expect(clippy::cast_precision_loss, reason = "a block has few samples")]
fn seconds(samples: usize) -> f64 {
    samples as f64 / f64::from(RATE)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{PIECE, testing::tone_at};

    fn muting(threshold: f32) -> Gate {
        Gate::new(GateSetup {
            threshold,
            mutes: true,
        })
    }

    /// Runs sound through a gate, and gives what comes out and every level.
    fn run(gate: &mut Gate, sound: &[f32]) -> (Vec<f32>, Vec<Level>) {
        let mut out = Vec::new();
        let mut levels = Vec::new();
        for piece in sound.as_chunks::<PIECE>().0 {
            let mut piece = *piece;
            levels.extend(gate.process(&mut piece));
            out.extend_from_slice(&piece);
        }
        (out, levels)
    }

    /// What `voiceGate.ts` makes of the same second of sound, 120 samples at a time: two words
    /// with a gap between them, over a faint hiss.
    #[test]
    fn it_does_what_the_gate_of_the_web_client_does() {
        #[expect(clippy::cast_precision_loss, reason = "whole numbers up to 256")]
        let saw = |index: usize| (((index * 7) % 256) as f32 - 128.0) / 128.0;
        let sound: Vec<f32> = (0..48_000)
            .map(|index| {
                let word = match index / 48 {
                    50..150 => 0.0625,
                    350..450 => 0.031_25,
                    _ => 0.0,
                };
                saw(index) * word + saw(index * 3) / 4096.0
            })
            .collect();
        let (out, levels) = run(&mut muting(-40.0), &sound);

        let first = [
            -77.2059, -29.8604, -28.8658, -28.7818, -28.7785, -35.4091, -49.5163,
        ];
        for (level, web) in levels.iter().zip(first) {
            assert!((level.decibels - web).abs() < 1e-3, "{level:?} {web}");
        }
        let speaks: Vec<bool> = levels.iter().map(|level| level.is_voice).collect();
        assert_eq!(speaks[..23], [&[false][..], &[true; 22]].concat());
        assert!(speaks[23..].iter().all(|&speaks| !speaks));

        // How much comes through, in ranges of milliseconds.
        for (range, web) in [
            (50..60, 11.142_03),
            (60..150, 135.201_02),
            (150..350, 1.172_08),
            (350..450, 75.085_88),
            (450..740, 1.699_20),
            (740..760, 0.117_06),
            (760..810, 0.132_09),
            (810..1000, 0.0),
        ] {
            let through: f32 = out[range.start * 48..range.end * 48]
                .iter()
                .map(|sample| sample.abs())
                .sum();
            assert!((through - web).abs() < 1e-2, "{range:?}: {through} {web}");
        }
        assert_eq!(out.iter().position(|&sample| sample != 0.0), Some(2400));
        assert_eq!(out.iter().rposition(|&sample| sample != 0.0), Some(38_759));
    }

    #[test]
    fn what_is_too_quiet_is_silence() {
        let (out, _) = run(&mut muting(-40.0), &tone_at(-50.0, 9600));

        assert!(out.iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn a_voice_opens_it_within_a_piece_and_is_not_changed_afterwards() {
        let mut gate = muting(-50.0);
        let sound = tone_at(-30.0, 4800);
        let (out, _) = run(&mut gate, &sound);

        assert!(gate.is_voice());
        assert_eq!(out[PIECE..], sound[PIECE..]);
    }

    #[test]
    fn it_stays_open_between_words_and_closes_softly() {
        let mut gate = muting(-50.0);
        run(&mut gate, &tone_at(-30.0, 4800));

        run(&mut gate, &vec![0.0; 150 * 48]);
        assert!(gate.is_voice(), "after 150 ms");
        assert!((gate.gain - 1.0).abs() < f64::EPSILON);

        run(&mut gate, &vec![0.0; 210 * 48]);
        assert!(!gate.is_voice(), "after 360 ms");
        assert!(gate.gain > 0.0, "it is still closing");

        run(&mut gate, &[0.0; 50 * 48]);
        assert!(gate.gain == 0.0, "after 410 ms");
    }

    #[test]
    fn one_that_does_not_mute_changes_nothing() {
        let mut gate = Gate::new(GateSetup {
            threshold: -20.0,
            mutes: false,
        });
        let sound = tone_at(-60.0, 4800);
        let (out, _) = run(&mut gate, &sound);

        assert!(!gate.is_voice());
        assert_eq!(out, sound);
    }

    #[test]
    fn another_threshold_counts_from_the_next_piece() {
        let mut gate = muting(-20.0);
        run(&mut gate, &tone_at(-40.0, 4800));
        assert!(!gate.is_voice());

        gate.set(GateSetup {
            threshold: -50.0,
            mutes: true,
        });
        run(&mut gate, &tone_at(-40.0, PIECE));
        assert!(gate.is_voice());
    }

    #[test]
    fn levels_come_about_every_32_ms() {
        let (_, levels) = run(
            &mut Gate::new(GateSetup::default()),
            &tone_at(-30.0, 480 * 48),
        );

        assert_eq!(levels.len(), 14);
        let last = levels.last().unwrap();
        assert!(
            last.is_voice && (last.decibels + 30.0).abs() < 1.0,
            "{last:?}"
        );
    }

    #[rstest]
    #[case::silence(0.0, QUIETEST)]
    #[case::no_number(f32::NAN, QUIETEST)]
    fn the_quietest_level_is_told_for(#[case] sample: f32, #[case] level: f32) {
        let (_, levels) = run(&mut Gate::new(GateSetup::default()), &[sample; 1920]);

        assert_eq!(
            levels,
            [Level {
                decibels: level,
                is_voice: false
            }]
        );
    }

    #[rstest]
    #[case::too_high(12.0, 0.0)]
    #[case::too_low(-180.0, -100.0)]
    #[case::between(-42.6, -43.0)]
    #[case::half(-42.5, -42.0)]
    #[case::no_number(f32::NAN, -50.0)]
    fn thresholds_are_whole_and_within_their_range(#[case] threshold: f32, #[case] used: f64) {
        let setup = GateSetup {
            threshold,
            mutes: true,
        };

        assert!((setup.threshold() - used).abs() < f64::EPSILON);
    }
}
