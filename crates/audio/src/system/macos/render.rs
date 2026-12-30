//! Speakers.

use std::sync::Arc;

use objc2_core_audio::kAudioDevicePropertyPreferredChannelsForStereo;
use parking_lot::Mutex;

use super::{
    Sign, Signs,
    device::{OUTPUT, Side},
    devices::{default_of, device},
    object::{GLOBAL, Listener, Refused, SYSTEM, one},
    problem,
};
use crate::{
    outlet::Outlet,
    speakers::{Fill, Played},
    worker::{Ending, Stop, Stream},
};

pub(super) struct Render {
    device: Option<String>,
    /// Only ever used by one open device at a time.
    fill: Arc<Mutex<Fill>>,
}

impl Render {
    pub(super) fn new(device: Option<String>, fill: Fill) -> Self {
        Self {
            device,
            fill: Arc::new(Mutex::new(fill)),
        }
    }

    fn work(&self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending, Refused> {
        let signs = Signs::new();
        // Before the device is opened, or a change in between would be missed.
        let _default = match self.device {
            None => Some(Listener::new(
                SYSTEM,
                default_of(OUTPUT),
                GLOBAL,
                signs.teller(Sign::Changed),
            )?),
            Some(_) => None,
        };
        let side = Side::of(device(self.device.as_deref(), OUTPUT)?, OUTPUT)?;
        let _listeners = side.listen(&signs)?;
        let fill = Arc::clone(&self.fill);
        let places = places(side);
        let mut outlet = Outlet::new(if places.len() == 1 { 1 } else { 2 }, side.rate);
        let mut samples = Vec::new();
        let _running = side.run(move |mut moment| {
            samples.resize(moment.buffers.frames() * places.len(), 0.0);
            let mut fill = fill.lock();
            outlet.fill(&mut samples, moment.distance, &mut |piece, latency| {
                fill(piece, Played { latency });
            });
            moment.buffers.write(&samples, &places);
        })?;
        let _waking = signs.until(stop);
        opened();

        Ok(signs.wait(&mut || None))
    }
}

impl Stream for Render {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(error)))
    }
}

/// Which channels are left and right. People can choose them, and a mixing desk has many.
fn places(side: Side) -> Vec<usize> {
    if side.channels == 1 {
        return vec![0];
    }
    let chosen = one::<[u32; 2]>(
        side.device,
        kAudioDevicePropertyPreferredChannelsForStereo,
        OUTPUT,
    );
    // Core Audio counts from 1.
    chosen
        .ok()
        .filter(|places| {
            places
                .iter()
                .all(|at| (1..=side.channels.into()).contains(at))
        })
        .map_or_else(
            || vec![0, 1],
            |places| places.iter().map(|at| *at as usize - 1).collect(),
        )
}
