//! Microphones.

use std::sync::Arc;

use parking_lot::Mutex;

use super::{
    Sign, Signs,
    device::{INPUT, Side},
    devices::{default_of, device},
    object::{GLOBAL, Listener, Refused, SYSTEM},
    permission::{self, Permission},
    problem,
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

    fn work(&self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, Refused> {
        let permission = permission::microphone();
        if permission == Permission::Refused {
            return Ok(Ending::Lost(Problem::Denied));
        }

        let signs = Signs::new();
        // Before the device is opened, or a change in between would be missed.
        let _default = match self.device {
            None => Some(Listener::new(
                SYSTEM,
                default_of(INPUT),
                GLOBAL,
                signs.teller(Sign::Changed),
            )?),
            Some(_) => None,
        };
        let side = Side::of(device(self.device.as_deref(), INPUT)?, INPUT)?;
        let _listeners = side.listen(&signs)?;
        let hear = Arc::clone(&self.hear);
        let mut intake = Intake::<PIECE>::new(side.channels, side.rate);
        let mut samples = Vec::new();
        let _running = side.run(move |mut moment| {
            moment.buffers.read(side.channels.into(), &mut samples);
            let mut hear = hear.lock();
            intake.push(&samples, moment.distance, &mut |piece, latency| {
                hear(piece, Heard { latency });
            });
        })?;
        let _waking = signs.until(stop);
        opened();

        Ok(signs.wait(&mut || match permission::microphone() {
            Permission::Refused => Some(Ending::Lost(Problem::Denied)),
            // What was opened before the answer can stay silent.
            Permission::Given if permission == Permission::Open => Some(Ending::Changed),
            _ => None,
        }))
    }
}

impl Stream for Capture {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(error)))
    }
}
