//! Speakers.

use std::{sync::Arc, time::Duration};

use windows::{
    Win32::Media::Audio::{IAudioClock, IAudioRenderClient, eRender},
    core::Result,
};

use super::{
    Clock, Preferred, UNITS,
    client::Client,
    devices::Notices,
    event::{Event, wait},
    problem,
};
use crate::{
    outlet::Outlet,
    speakers::{Fill, Played},
    worker::{Ending, Stop, Stream},
};

/// How much a device can have, in milliseconds.
const ROOM: u32 = 60;
/// How much it always has after it was filled. It takes 10 ms at a time, so a thread can be
/// 10 ms late before there is a gap, for example because of a game.
const FILLED: u32 = 20;
/// See `capture`.
const LOOK_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Render {
    device: Option<String>,
    fill: Fill,
}

impl Render {
    pub(super) fn new(device: Option<String>, fill: Fill) -> Self {
        Self { device, fill }
    }

    fn work(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Result<Ending> {
        let _preferred = Preferred::new();
        let (wanted, other) = (Event::new()?, Event::new()?);
        // Before the device is opened, or a change in between would be missed.
        let _notices = match self.device {
            None => Some(Notices::new(Some(eRender), &other)?),
            Some(_) => None,
        };
        let client = Client::open(eRender, self.device.as_deref(), ROOM, &wanted)?;
        let mut queue = Queue::of(&client)?;
        let mut outlet = Outlet::new(client.channels, client.rate);
        queue.fill(&mut outlet, &mut self.fill)?;
        let _running = client.start()?;
        let wake = Arc::clone(&other);
        let _waking = stop.waking(move || wake.set());
        opened();

        loop {
            if wait([&*other, &*wanted], LOOK_EVERY)? == Some(0) {
                return Ok(if stop.is_wanted() {
                    Ending::Stopped
                } else {
                    Ending::Changed
                });
            }
            queue.fill(&mut outlet, &mut self.fill)?;
        }
    }
}

impl Stream for Render {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        self.work(stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(&error)))
    }
}

/// What a device will play.
struct Queue<'a> {
    client: &'a Client,
    render: IAudioRenderClient,
    position: IAudioClock,
    /// Units of the position in a second.
    per_second: u64,
    clock: Clock,
    /// All frames it ever got.
    written: u64,
    /// How many frames it has after it was filled.
    filled: u32,
}

impl<'a> Queue<'a> {
    fn of(client: &'a Client) -> Result<Self> {
        #[expect(unsafe_code, reason = "calls to Windows")]
        // SAFETY: They take nothing.
        let (render, position, per_second) = unsafe {
            let position: IAudioClock = client.audio.GetService()?;
            let per_second = position.GetFrequency()?;
            (client.audio.GetService()?, position, per_second)
        };
        Ok(Self {
            client,
            render,
            position,
            per_second: per_second.max(1),
            clock: Clock::new(),
            written: 0,
            filled: (client.rate * FILLED / 1000).min(client.room()?),
        })
    }

    fn fill(&mut self, outlet: &mut Outlet, fill: &mut Fill) -> Result<()> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        let waiting = unsafe { self.client.audio.GetCurrentPadding() }?;
        let frames = self.filled.saturating_sub(waiting);
        if frames == 0 {
            return Ok(());
        }

        let until = self.until(waiting)?;
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: So many frames are free.
        let data = unsafe { self.render.GetBuffer(frames) }?;
        let count = frames as usize * usize::from(self.client.channels);
        #[expect(unsafe_code, reason = "Windows gives a pointer")]
        #[expect(clippy::cast_ptr_alignment, reason = "Windows aligns it to frames")]
        // SAFETY: There is room for so many frames of the format it was opened with, until
        // they are released below, and Windows does not read them before.
        let samples = unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), count) };
        outlet.fill(samples, until, &mut |piece, latency| {
            fill(piece, Played { latency });
        });

        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: These are the frames of the last call, all are written, and nothing points
        // to them any more.
        unsafe { self.render.ReleaseBuffer(frames, 0) }?;
        self.written += u64::from(frames);
        Ok(())
    }

    /// How long it takes until the next frame is heard.
    fn until(&self, waiting: u32) -> Result<Duration> {
        let (mut position, mut stamp) = (0, 0);
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Both numbers are written before the call returns.
        unsafe {
            self.position
                .GetPosition(&raw mut position, Some(&raw mut stamp))
        }?;
        let written = units(self.written, self.client.rate.into());
        let heard = units(position, self.per_second);
        let since = self.clock.now().saturating_sub(stamp);
        // Before it runs, and after a gap, the position says less than what waits.
        let least = units(waiting.into(), self.client.rate.into());
        let until = written.saturating_sub(heard).saturating_sub(since);
        Ok(Duration::from_nanos(until.max(least) * 100))
    }
}

/// So many of `per_second` in units of 100 ns.
fn units(count: u64, per_second: u64) -> u64 {
    let units = u128::from(count) * u128::from(UNITS) / u128::from(per_second);
    u64::try_from(units).unwrap_or(u64::MAX)
}
