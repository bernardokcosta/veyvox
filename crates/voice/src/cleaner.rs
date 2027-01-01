use std::time::Duration;

use crate::{Deep, Isolation, PIECE, RATE};

/// How many pieces [`Deep`] hears before it is used: it has to get to know the room.
const WARM: usize = 50;
/// The most of the time that it may work. A computer that needs more has other things to do,
/// and a browser would not be done before the next samples are due.
const MOST: f32 = 0.2;
/// How long that is measured.
const MEASURED: usize = 2 * RATE as usize;

/// Takes out everything that is not a voice: with [`Deep`] if there is one and the computer is
/// fast enough, otherwise with [`Isolation`].
#[derive(Debug)]
pub struct Cleaner {
    light: Isolation,
    deep: Option<Deep>,
    /// How many pieces it heard.
    heard: usize,
    worked: Duration,
    sounded: usize,
}

impl Default for Cleaner {
    fn default() -> Self {
        Self::new()
    }
}

impl Cleaner {
    /// Has heard nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            light: Isolation::new(),
            deep: None,
            heard: 0,
            worked: Duration::ZERO,
            sounded: 0,
        }
    }

    /// Gets the better one, and uses it as soon as that knows the room.
    pub fn learn(&mut self, deep: Deep) {
        self.deep = Some(deep);
        self.forget();
    }

    /// Whether it uses the better one.
    #[must_use]
    pub const fn is_deep(&self) -> bool {
        self.deep.is_some() && self.heard > WARM
    }

    /// It is as if it had heard nothing yet.
    pub(crate) fn forget(&mut self) {
        self.light = Isolation::new();
        if let Some(deep) = &mut self.deep {
            deep.forget();
        }
        self.heard = 0;
        self.worked = Duration::ZERO;
        self.sounded = 0;
    }

    /// Replaces a piece by the voice in an earlier one.
    pub fn process(&mut self, piece: &mut [f32; PIECE]) {
        let Some(deep) = &mut self.deep else {
            self.light.process(piece);
            return;
        };
        self.heard = (self.heard + 1).min(WARM + 1);
        if self.heard > WARM {
            deep.process(piece);
            return;
        }

        let mut better = *piece;
        deep.process(&mut better);
        self.light.process(piece);
        if self.heard == WARM {
            #[expect(clippy::cast_precision_loss, reason = "there are 480")]
            for (at, (sample, better)) in piece.iter_mut().zip(better).enumerate() {
                *sample += (better - *sample) * at as f32 / PIECE as f32;
            }
        }
    }

    /// Says how long it took to work on so many samples, with all that is done to them. Gives
    /// up the better one where that is too long.
    pub fn took(&mut self, time: Duration, samples: usize) {
        if !self.is_deep() {
            return;
        }
        self.worked += time;
        self.sounded += samples;
        if self.sounded < MEASURED {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "it is about two seconds")]
        let sounded = self.sounded as f32 / RATE as f32;
        if self.worked.as_secs_f32() > MOST * sounded {
            self.deep = None;
        }
        self.worked = Duration::ZERO;
        self.sounded = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MODEL, testing::noise};

    const ONE: usize = PIECE;

    fn learned() -> Cleaner {
        let mut cleaner = Cleaner::new();
        cleaner.learn(Deep::new(MODEL).unwrap());
        cleaner
    }

    fn hear(cleaner: &mut Cleaner, pieces: usize) {
        for piece in noise(0.05, pieces * PIECE).as_chunks::<PIECE>().0 {
            cleaner.process(&mut { *piece });
        }
    }

    #[test]
    fn uses_the_better_one_once_it_knows_the_room() {
        let mut cleaner = learned();
        hear(&mut cleaner, WARM);
        assert!(!cleaner.is_deep());
        hear(&mut cleaner, 1);
        assert!(cleaner.is_deep());
    }

    #[test]
    fn works_without_the_better_one() {
        let mut cleaner = Cleaner::new();
        hear(&mut cleaner, 2 * WARM);
        assert!(!cleaner.is_deep());
    }

    #[test]
    fn gives_up_the_better_one_on_a_slow_computer() {
        let mut cleaner = learned();
        hear(&mut cleaner, WARM + 1);
        for _ in 0..200 {
            cleaner.took(Duration::from_micros(2100), ONE);
        }
        assert!(!cleaner.is_deep());
    }

    #[test]
    fn one_slow_moment_is_not_a_slow_computer() {
        let mut cleaner = learned();
        hear(&mut cleaner, WARM + 1);
        cleaner.took(Duration::from_millis(200), ONE);
        for _ in 0..800 {
            cleaner.took(Duration::from_micros(500), ONE);
        }
        assert!(cleaner.is_deep());
    }
}
