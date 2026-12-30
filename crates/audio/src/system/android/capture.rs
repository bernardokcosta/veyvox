//! Microphones.

use std::sync::Arc;

use ndk::audio::{
    AudioDirection, AudioError, AudioInputPreset, AudioPerformanceMode, AudioStreamBuilder,
};
use parking_lot::Mutex;

use super::{
    devices::{self, InCall},
    stream::{Running, Signs, distance, problem, rate},
};
use crate::{
    PIECE, Problem,
    intake::Intake,
    microphone::{Hear, Heard},
    worker::{Ending, Stop, Stream},
};

pub(super) struct Capture {
    device: Option<String>,
    /// Only ever used by one open device at a time.
    hear: Arc<Mutex<Hear>>,
}

impl Capture {
    pub(super) fn new(device: Option<String>, hear: Hear) -> Self {
        Self {
            device,
            hear: Arc::new(Mutex::new(hear)),
        }
    }

    fn work(&self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, AudioError> {
        if !devices::may_hear() {
            return Ok(Ending::Lost(Problem::Denied));
        }
        let device = match &self.device {
            Some(key) => match devices::number_of(key, true) {
                Some(number) => number,
                None => return Ok(Ending::Lost(Problem::Missing)),
            },
            None => 0,
        };

        let _in_call = InCall::begin();
        let signs = Signs::new();
        let hear = Arc::clone(&self.hear);
        let mut intake: Option<Intake<PIECE>> = None;
        let builder = AudioStreamBuilder::new()?
            .direction(AudioDirection::Input)
            .device_id(device)
            .channel_count(1)
            // The phone takes its own sound out of it.
            .input_preset(AudioInputPreset::VoiceCommunication)
            .performance_mode(AudioPerformanceMode::LowLatency);
        let _running = Running::begin(builder, &signs, move |stream, samples| {
            let intake = intake.get_or_insert_with(|| Intake::new(1, rate(stream)));
            let mut hear = hear.lock();
            let age = distance(stream, stream.frames_read());
            intake.push(samples, age, &mut |piece, latency| {
                hear(piece, Heard { latency });
            });
        })?;
        let _waking = signs.until(stop);
        opened();

        Ok(signs.wait(self.device.is_none()))
    }
}

impl Stream for Capture {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(error)))
    }
}
