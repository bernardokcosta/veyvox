//! Speakers.

use std::sync::Arc;

use ndk::audio::{
    AudioContentType, AudioDirection, AudioError, AudioPerformanceMode, AudioStreamBuilder,
    AudioUsage,
};
use parking_lot::Mutex;

use super::{
    devices::{self, InCall},
    stream::{Running, Signs, distance, problem, rate},
};
use crate::{
    Problem,
    outlet::Outlet,
    speakers::{Fill, Played, Purpose},
    worker::{Ending, Stop, Stream},
};

pub(super) struct Render {
    device: Option<String>,
    purpose: Purpose,
    /// Only ever used by one open device at a time.
    fill: Arc<Mutex<Fill>>,
}

impl Render {
    pub(super) fn new(device: Option<String>, purpose: Purpose, fill: Fill) -> Self {
        Self {
            device,
            purpose,
            fill: Arc::new(Mutex::new(fill)),
        }
    }

    fn work(&self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, AudioError> {
        let signs = Signs::new();
        let builder = AudioStreamBuilder::new()?
            .direction(AudioDirection::Output)
            .channel_count(2);
        let (builder, _in_call) = match self.purpose {
            Purpose::Call => {
                // A call goes where the whole phone has it, with everything that hears it.
                let in_call = InCall::begin();
                devices::send_calls_to(self.device.as_deref());
                let builder = builder
                    .usage(AudioUsage::VoiceCommunication)
                    .content_type(AudioContentType::Speech)
                    .performance_mode(AudioPerformanceMode::LowLatency);
                (builder, Some(in_call))
            }
            Purpose::Film => {
                let number = match &self.device {
                    Some(key) => match devices::number_of(key, false) {
                        Some(number) => number,
                        None => return Ok(Ending::Lost(Problem::Missing)),
                    },
                    None => 0,
                };
                let builder = builder
                    .device_id(number)
                    .usage(AudioUsage::Media)
                    .content_type(AudioContentType::Movie)
                    // Nobody answers a film: the phone can sleep between larger pieces.
                    .performance_mode(AudioPerformanceMode::PowerSaving);
                (builder, None)
            }
        };
        let fill = Arc::clone(&self.fill);
        let mut outlet: Option<Outlet> = None;
        let _running = Running::begin(builder, &signs, move |stream, samples| {
            let outlet = outlet.get_or_insert_with(|| Outlet::new(2, rate(stream)));
            let mut fill = fill.lock();
            let until = distance(stream, stream.frames_written());
            outlet.fill(samples, until, &mut |piece, latency| {
                fill(piece, Played { latency });
            });
        })?;
        let _waking = signs.until(stop);
        opened();

        Ok(signs.wait(self.device.is_none() || self.purpose == Purpose::Call))
    }
}

impl Stream for Render {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(error)))
    }
}
