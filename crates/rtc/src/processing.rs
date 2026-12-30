//! Makes a microphone fit for others, with what Chromium uses for it.

use libwebrtc::native::apm::AudioProcessingModule;

use crate::sound::{CHANNELS_HEARD, FRAME, RATE};

/// What is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessingSetup {
    /// Takes out what the speakers play.
    pub cancels_echo: bool,
    /// Takes out what is always there.
    pub suppresses_noise: bool,
    /// Brings quiet and loud voices to the same level.
    pub levels: bool,
}

impl ProcessingSetup {
    const fn is_nothing(self) -> bool {
        !(self.cancels_echo || self.suppresses_noise || self.levels)
    }
}

/// Works on a microphone with one channel, 10 ms at a time.
pub struct Processing {
    setup: ProcessingSetup,
    module: Option<AudioProcessingModule>,
}

impl Processing {
    /// Knows nothing of the room yet: it takes a moment until the echo is gone.
    #[must_use]
    pub fn new(setup: ProcessingSetup) -> Self {
        let module = (!setup.is_nothing()).then(|| {
            // Rumble helps nobody, and disturbs the others.
            let has_high_pass = true;
            AudioProcessingModule::new(
                setup.cancels_echo,
                setup.levels,
                has_high_pass,
                setup.suppresses_noise,
            )
        });
        Self { setup, module }
    }

    /// What it does.
    #[must_use]
    pub const fn setup(&self) -> ProcessingSetup {
        self.setup
    }

    /// What the speakers are about to play, two channels in turn. Has to come before the
    /// microphone hears it.
    pub fn played(&mut self, samples: &mut [i16; FRAME * CHANNELS_HEARD]) {
        if !self.setup.cancels_echo {
            return;
        }
        if let Some(module) = &mut self.module {
            let channels = i32::try_from(CHANNELS_HEARD).unwrap_or(1);
            let done = module.process_reverse_stream(samples, RATE.cast_signed(), channels);
            log(done);
        }
    }

    /// Works on what the microphone heard. `delay_ms` is how long a sound takes from
    /// [`Self::played`] through the room to here.
    pub fn work(&mut self, samples: &mut [i16; FRAME], delay_ms: i32) {
        if let Some(module) = &mut self.module {
            if self.setup.cancels_echo {
                log(module.set_stream_delay_ms(delay_ms));
            }
            log(module.process_stream(samples, RATE.cast_signed(), 1));
        }
    }
}

fn log(done: Result<(), libwebrtc::RtcError>) {
    if let Err(error) = done {
        tracing::debug!(error = error.message, "sound was not processed");
    }
}
