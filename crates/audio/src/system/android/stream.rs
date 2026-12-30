//! What microphones and speakers have in common.

use std::{
    ffi::c_void,
    ptr::NonNull,
    slice,
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use ndk::audio::{
    AudioCallbackResult, AudioError, AudioFormat, AudioStream, AudioStreamBuilder,
    AudioStreamState, Clockid,
};
use rustix::time::{ClockId, clock_gettime};

use crate::{
    Problem,
    intake::length,
    worker::{Ending, Stop, Waking},
};

/// How long a device has to stop before it is closed anyway.
const PATIENCE: Duration = Duration::from_millis(500);

/// What the thread of a device is woken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Stop,
    Failed(AudioError),
}

/// Where signs come from and go to.
pub(super) struct Signs {
    tell: Sender<Sign>,
    told: Receiver<Sign>,
}

impl Signs {
    pub(super) fn new() -> Self {
        let (tell, told) = channel();
        Self { tell, told }
    }

    pub(super) fn until<'a>(&self, stop: &'a Stop) -> Waking<'a> {
        let tell = self.tell.clone();
        stop.waking(move || {
            // Nobody listens any more once the device is closed.
            let _ = tell.send(Sign::Stop);
        })
    }

    /// Waits until something ends it. A stream without a device of its own is opened anew
    /// when Android has another one for it, and says so as an error.
    pub(super) fn wait(&self, is_default: bool) -> Ending {
        match self.told.recv() {
            Ok(Sign::Failed(AudioError::Disconnected)) if is_default => Ending::Changed,
            Ok(Sign::Failed(error)) => Ending::Lost(problem(error)),
            // It cannot be closed: this has a sender itself.
            Ok(Sign::Stop) | Err(_) => Ending::Stopped,
        }
    }
}

/// An open stream that runs.
pub(super) struct Running(AudioStream);

impl Running {
    /// Opens and begins. `work` gets the samples of all channels in turn.
    pub(super) fn begin(
        builder: AudioStreamBuilder,
        signs: &Signs,
        mut work: impl FnMut(&AudioStream, &mut [f32]) + Send + 'static,
    ) -> Result<Self, AudioError> {
        let failed = signs.tell.clone();
        let stream = builder
            .format(AudioFormat::PCM_Float)
            .data_callback(Box::new(move |stream, samples, frames| {
                with_frames(stream, samples, frames, &mut work);
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(move |_, error| {
                // As above.
                let _ = failed.send(Sign::Failed(error));
            }))
            .open_stream()?;
        stream.request_start()?;
        Ok(Self(stream))
    }
}

impl Drop for Running {
    /// Closing it while it still asks for sound fails on some phones.
    fn drop(&mut self) {
        if self.0.request_stop().is_err() {
            return;
        }
        let mut state = AudioStreamState::Stopping;
        while state == AudioStreamState::Stopping {
            let next = self.0.wait_for_state_change(state, timeout());
            let Ok(next) = next else {
                return;
            };
            state = next;
        }
    }
}

fn timeout() -> i64 {
    i64::try_from(PATIENCE.as_nanos()).unwrap_or(i64::MAX)
}

/// Does the work of a callback with the samples that it is for.
#[expect(unsafe_code, reason = "a callback gets an address")]
fn with_frames(
    stream: &AudioStream,
    samples: *mut c_void,
    frames: i32,
    work: &mut impl FnMut(&AudioStream, &mut [f32]),
) {
    let count =
        usize::try_from(frames).unwrap_or(0) * usize::try_from(stream.channel_count()).unwrap_or(0);
    let Some(start) = NonNull::new(samples.cast::<f32>()) else {
        return;
    };
    // SAFETY: AAudio gives room for so many frames of the format that was asked for, and
    // nobody else has it until the callback is over. All bits are zero, or sound.
    let samples = unsafe { slice::from_raw_parts_mut(start.as_ptr(), count) };
    work(stream, samples);
}

pub(super) fn rate(stream: &AudioStream) -> u32 {
    u32::try_from(stream.sample_rate()).unwrap_or(crate::RATE)
}

/// How far a frame is from the device now, in time. It is known a short while after the
/// beginning; until then it is what the buffer holds.
pub(super) fn distance(stream: &AudioStream, frame: i64) -> Duration {
    let rate = rate(stream);
    let known = stream.timestamp(Clockid::Monotonic).ok().map(|then| {
        let now = clock_gettime(ClockId::Monotonic);
        let now = now.tv_sec * 1_000_000_000 + now.tv_nsec;
        let frames = i128::from(frame - then.frame_position);
        let at = i128::from(then.time_nanoseconds) + frames * 1_000_000_000 / i128::from(rate);
        let apart = (at - i128::from(now)).unsigned_abs();
        Duration::from_nanos(u64::try_from(apart).unwrap_or(u64::MAX))
    });
    known
        .filter(|apart| *apart < Duration::from_secs(1))
        .unwrap_or_else(|| {
            let held = usize::try_from(stream.buffer_size_in_frames()).unwrap_or(0);
            length(held, rate)
        })
}

/// What an error means for whoever wanted the device.
pub(super) fn problem(error: AudioError) -> Problem {
    let problem = match error {
        AudioError::Disconnected => Problem::Missing,
        AudioError::Unavailable | AudioError::NoFreeHandles => Problem::Busy,
        _ => Problem::Failed,
    };
    tracing::debug!(%error, ?problem, "a device failed");
    problem
}
