//! Microphones.

use std::{sync::Arc, time::Duration};

use windows::{
    Win32::Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, IAudioCaptureClient,
        eCapture,
    },
    core::Result,
};

use super::{
    Clock, Preferred,
    client::Client,
    devices::Notices,
    event::{Event, wait},
    problem,
};
use crate::{
    PIECE,
    intake::{Intake, length},
    microphone::{Hear, Heard},
    worker::{Ending, Stop, Stream},
};

/// How much a device keeps for a thread that is late, in milliseconds.
const ROOM: u32 = 100;
/// How often to look at a device that tells nothing: one that was unplugged does not set its
/// event any more, but says so when it is asked.
const LOOK_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Capture {
    device: Option<String>,
    hear: Hear,
}

impl Capture {
    pub(super) fn new(device: Option<String>, hear: Hear) -> Self {
        Self { device, hear }
    }

    fn work(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending> {
        let _preferred = Preferred::new();
        let (sound, other) = (Event::new()?, Event::new()?);
        // Before the device is opened, or a change in between would be missed.
        let _notices = match self.device {
            None => Some(Notices::new(Some(eCapture), &other)?),
            Some(_) => None,
        };
        let client = Client::open(eCapture, self.device.as_deref(), ROOM, &sound)?;
        let packets = Packets::of(&client)?;
        let mut intake = Intake::<PIECE>::new(client.channels, client.rate);
        let _running = client.start()?;
        let wake = Arc::clone(&other);
        let _waking = stop.waking(move || wake.set());
        opened();

        loop {
            if wait([&*other, &*sound], LOOK_EVERY)? == Some(0) {
                return Ok(if stop.is_wanted() {
                    Ending::Stopped
                } else {
                    Ending::Changed
                });
            }
            while packets.next(&mut |samples, age| {
                intake.push(samples, age, &mut |piece, latency| {
                    (self.hear)(piece, Heard { latency });
                });
            })? {}
        }
    }
}

impl Stream for Capture {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(&error)))
    }
}

/// What a device heard and nobody took yet.
pub(super) struct Packets {
    client: IAudioCaptureClient,
    channels: usize,
    rate: u32,
    clock: Clock,
    silence: Vec<f32>,
}

impl Packets {
    pub(super) fn of(client: &Client) -> Result<Self> {
        let channels = usize::from(client.channels);
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        let packets = unsafe { client.audio.GetService() }?;
        Ok(Self {
            client: packets,
            channels,
            rate: client.rate,
            clock: Clock::new(),
            silence: vec![0.0; client.room()? as usize * channels],
        })
    }

    /// Gives the next samples, and how long ago the first one was heard. `false` if there are
    /// none.
    pub(super) fn next(&self, hear: &mut dyn FnMut(&[f32], Duration)) -> Result<bool> {
        let mut data = std::ptr::null_mut();
        let (mut frames, mut flags, mut stamp) = (0, 0, 0);
        #[expect(unsafe_code, reason = "calls to Windows")]
        // SAFETY: All numbers are written before the call returns.
        unsafe {
            if self.client.GetNextPacketSize()? == 0 {
                return Ok(false);
            }
            self.client.GetBuffer(
                &raw mut data,
                &raw mut frames,
                &raw mut flags,
                None,
                Some(&raw mut stamp),
            )?;
        }

        let is = |flag: i32| flags & flag.cast_unsigned() != 0;
        let count = frames as usize * self.channels;
        let samples = if is(AUDCLNT_BUFFERFLAGS_SILENT.0) || data.is_null() {
            // What is in memory means nothing then.
            &self.silence[..count.min(self.silence.len())]
        } else {
            #[expect(unsafe_code, reason = "Windows gives a pointer")]
            // SAFETY: Windows says that so many frames of the format it was opened with are
            // there, until they are released below.
            unsafe {
                std::slice::from_raw_parts(data.cast(), count)
            }
        };
        let age = if is(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0) || stamp == 0 {
            length(frames as usize, self.rate)
        } else {
            Duration::from_nanos(self.clock.now().saturating_sub(stamp) * 100)
        };
        hear(samples, age);

        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: These are the frames of the last call, and nothing points to them any more.
        unsafe { self.client.ReleaseBuffer(frames) }?;
        Ok(true)
    }
}
