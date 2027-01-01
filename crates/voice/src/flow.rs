use std::time::Duration;

use crate::{Chain, Deep, Heard, Level, PIECE, Setup};

/// A [`Chain`] for sound that comes in other pieces: a browser gives 128 samples at a time.
///
/// Only isolation needs whole pieces. Without it nothing comes out later than it came.
#[derive(Debug)]
pub struct Flow {
    chain: Chain,
    /// What came since the last whole piece, from the start.
    coming: [f32; PIECE],
    /// The last whole piece, of which just as much is gone.
    going: [f32; PIECE],
    place: usize,
    is_voice: bool,
}

impl Flow {
    /// Has heard nothing yet.
    #[must_use]
    pub fn new(setup: Setup) -> Self {
        Self {
            chain: Chain::new(setup),
            coming: [0.0; PIECE],
            going: [0.0; PIECE],
            place: 0,
            is_voice: false,
        }
    }

    /// Does something else from the next samples on.
    pub fn set(&mut self, setup: Setup) {
        if setup.isolates != self.chain.isolates() {
            self.going = [0.0; PIECE];
            self.place = 0;
        }
        self.chain.set(setup);
    }

    /// Isolates voices better from now on.
    pub fn learn(&mut self, deep: Deep) {
        self.chain.learn(deep);
    }

    /// Says how long it took to work on so many samples.
    pub fn took(&mut self, time: Duration, samples: usize) {
        self.chain.took(time, samples);
    }

    /// Changes samples, however many there are.
    pub fn process(&mut self, samples: &mut [f32]) -> Heard {
        if !self.chain.isolates() {
            return self.chain.finish(samples);
        }

        let mut level: Option<Level> = None;
        for sample in samples {
            self.coming[self.place] = *sample;
            *sample = self.going[self.place];
            self.place += 1;
            if self.place == PIECE {
                self.place = 0;
                self.going = self.coming;
                let heard = self.chain.process(&mut self.going);
                self.is_voice = heard.is_voice;
                level = heard.level.or(level);
            }
        }
        Heard {
            is_voice: self.is_voice,
            level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::tones;

    /// What a browser gives at a time.
    const QUANTUM: usize = 128;

    const PLAIN: Setup = Setup {
        isolates: false,
        volume: 100,
        gate: Some(-50.0),
        is_silenced: false,
    };

    fn run(flow: &mut Flow, sound: &[f32]) -> (Vec<f32>, Vec<Heard>) {
        let mut out = sound.to_vec();
        let heard = out
            .chunks_mut(QUANTUM)
            .map(|samples| flow.process(samples))
            .collect();
        (out, heard)
    }

    #[test]
    fn without_isolation_a_voice_comes_out_when_it_comes_in() {
        let sound = tones(&[(200.0, 0.1)], 9600);
        let (out, heard) = run(&mut Flow::new(PLAIN), &sound);

        assert_eq!(out[960..], sound[960..]);
        assert!(heard.last().unwrap().is_voice);
        let levels = heard.iter().filter(|it| it.level.is_some()).count();
        assert!((5..=7).contains(&levels), "{levels}");
    }

    #[test]
    fn isolation_gives_the_same_as_for_whole_pieces_one_piece_later() {
        let setup = Setup {
            isolates: true,
            gate: None,
            ..PLAIN
        };
        let sound = tones(&[(200.0, 0.1), (400.0, 0.05)], 20 * PIECE);
        let (out, _) = run(&mut Flow::new(setup), &sound);

        let mut chain = Chain::new(setup);
        let mut whole = sound;
        for piece in whole.as_chunks_mut::<PIECE>().0 {
            chain.process(piece);
        }
        assert_eq!(out[PIECE..], whole[..19 * PIECE]);
    }

    #[test]
    fn nothing_old_comes_out_when_isolation_begins_again() {
        let isolating = Setup {
            isolates: true,
            ..PLAIN
        };
        let mut flow = Flow::new(isolating);
        run(&mut flow, &tones(&[(200.0, 0.1)], 9600));
        flow.set(PLAIN);
        flow.set(isolating);

        let (out, _) = run(&mut flow, &[0.0; 256]);
        assert!(out.iter().all(|&sample| sample == 0.0));
    }
}
