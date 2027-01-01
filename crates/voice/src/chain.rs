use std::time::Duration;

use crate::{Cleaner, Deep, Gate, GateSetup, Level, PIECE, Volume};

/// What somebody wants to be done to their voice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    /// Takes out everything that is not a voice.
    pub isolates: bool,
    /// In percent.
    pub volume: u16,
    /// Lets nothing through that is quieter, in dBFS.
    pub gate: Option<f32>,
    /// Nothing but silence comes out.
    pub is_silenced: bool,
}

impl Setup {
    fn gate(self) -> GateSetup {
        let usual = GateSetup::default();
        GateSetup {
            threshold: self.gate.unwrap_or(usual.threshold),
            mutes: self.gate.is_some(),
        }
    }
}

/// What was in a piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// Whether the others hear a voice in it.
    pub is_voice: bool,
    /// Every 32 ms, to show it.
    pub level: Option<Level>,
}

/// Everything that is done to a voice after the echo is gone.
#[derive(Debug)]
pub struct Chain {
    cleaner: Cleaner,
    isolates: bool,
    volume: Volume,
    gate: Gate,
    is_silenced: bool,
}

impl Chain {
    /// Has heard nothing yet.
    #[must_use]
    pub fn new(setup: Setup) -> Self {
        Self {
            cleaner: Cleaner::new(),
            isolates: setup.isolates,
            volume: Volume::new(setup.volume),
            gate: Gate::new(setup.gate()),
            is_silenced: setup.is_silenced,
        }
    }

    /// Does something else from the next piece on.
    pub fn set(&mut self, setup: Setup) {
        if setup.isolates && !self.isolates {
            self.cleaner.forget();
        }
        self.isolates = setup.isolates;
        self.volume.set(setup.volume);
        self.gate.set(setup.gate());
        self.is_silenced = setup.is_silenced;
    }

    pub(crate) const fn isolates(&self) -> bool {
        self.isolates
    }

    /// Isolates voices better from now on, see [`Cleaner`].
    pub fn learn(&mut self, deep: Deep) {
        self.cleaner.learn(deep);
    }

    /// Says how long it took to work on so many samples, see [`Cleaner::took`].
    pub fn took(&mut self, time: Duration, samples: usize) {
        if self.isolates {
            self.cleaner.took(time, samples);
        }
    }

    /// Changes a piece.
    pub fn process(&mut self, piece: &mut [f32; PIECE]) -> Heard {
        if self.isolates {
            self.cleaner.process(piece);
        }
        self.finish(piece)
    }

    /// All that does not need a whole piece.
    pub(crate) fn finish(&mut self, samples: &mut [f32]) -> Heard {
        self.volume.process(samples);
        let level = self.gate.process(samples);
        if self.is_silenced {
            samples.fill(0.0);
        }
        Heard {
            is_voice: self.gate.is_voice() && !self.is_silenced,
            level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Setup = Setup {
        isolates: false,
        volume: 100,
        gate: None,
        is_silenced: false,
    };

    /// The last sample and whether it is a voice after some pieces with this level.
    fn after(chain: &mut Chain, sample: f32) -> (f32, bool) {
        let mut last = (0.0, false);
        for _ in 0..60 {
            let mut piece = [sample; PIECE];
            let heard = chain.process(&mut piece);
            last = (piece[PIECE - 1], heard.is_voice);
        }
        last
    }

    #[test]
    fn a_voice_goes_through_and_is_one() {
        let mut chain = Chain::new(PLAIN);
        assert_eq!(after(&mut chain, 0.1), (0.1, true));
        assert_eq!(after(&mut chain, 0.001), (0.001, false));
    }

    #[test]
    fn a_gate_lets_nothing_quiet_through() {
        let mut chain = Chain::new(Setup {
            gate: Some(-30.0),
            ..PLAIN
        });
        assert_eq!(after(&mut chain, 0.01), (0.0, false));
        assert_eq!(after(&mut chain, 0.1), (0.1, true));
    }

    #[test]
    fn who_is_silenced_is_silent_and_does_not_speak() {
        let mut chain = Chain::new(PLAIN);
        chain.set(Setup {
            is_silenced: true,
            ..PLAIN
        });
        assert_eq!(after(&mut chain, 0.1), (0.0, false));
        chain.set(PLAIN);
        assert_eq!(after(&mut chain, 0.1), (0.1, true));
    }

    #[test]
    fn the_volume_counts_before_the_gate() {
        let mut chain = Chain::new(Setup {
            gate: Some(-30.0),
            volume: 200,
            ..PLAIN
        });
        let (sample, is_voice) = after(&mut chain, 0.02);
        assert!(is_voice && (sample - 0.04).abs() < 1e-3, "{sample}");
    }
}
