//! What the speakers play and the microphone hears again.

use std::time::Duration;

use parking_lot::Mutex;
use veyvox_rtc::{CHANNELS_HEARD, FRAME, Processing, ProcessingSetup};

struct State {
    processing: Processing,
    /// How long it takes until something that is played is heard.
    to_speakers: Duration,
}

/// Knows what is played, and works on what the microphone hears.
pub(crate) struct Echo(Mutex<State>);

impl Default for Echo {
    fn default() -> Self {
        Self(Mutex::new(State {
            processing: Processing::new(ProcessingSetup::default()),
            to_speakers: Duration::ZERO,
        }))
    }
}

impl Echo {
    /// Works in another way from now on. It has to learn the room anew then.
    pub(crate) fn set(&self, setup: ProcessingSetup) {
        let mut state = self.0.lock();
        if state.processing.setup() != setup {
            state.processing = Processing::new(setup);
        }
    }

    /// This is about to be played.
    pub(crate) fn played(&self, samples: &mut [i16; FRAME * CHANNELS_HEARD], latency: Duration) {
        let mut state = self.0.lock();
        state.to_speakers = latency;
        state.processing.played(samples);
    }

    /// Works on what the microphone heard this long ago.
    pub(crate) fn work(&self, samples: &mut [i16; FRAME], latency: Duration) {
        let mut state = self.0.lock();
        let delay = (state.to_speakers + latency).as_millis();
        let delay = i32::try_from(delay).unwrap_or(i32::MAX);
        state.processing.work(samples, delay);
    }
}
