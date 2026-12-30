//! An open device.

use std::{ffi::c_void, ptr::NonNull, time::Duration};

use block2::RcBlock;
use objc2_core_audio::{
    AudioConvertHostTimeToNanos, AudioDeviceCreateIOProcIDWithBlock, AudioDeviceDestroyIOProcID,
    AudioDeviceIOProcID, AudioDeviceStart, AudioDeviceStop, AudioGetCurrentHostTime, AudioObjectID,
    AudioObjectPropertyScope, kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyIOProcStreamUsage, kAudioDevicePropertyLatency,
    kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyStreamConfiguration,
    kAudioDevicePropertyStreams, kAudioHardwareUnsupportedOperationError,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioStreamPropertyLatency,
    kAudioStreamPropertyVirtualFormat,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp, AudioTimeStampFlags,
    kAudioFormatFlagIsFloat,
};
use parking_lot::Mutex;

use super::{
    Sign, Signs,
    object::{GLOBAL, Listener, Refused, done, list, one, set},
};
use crate::intake::length;

pub(super) const INPUT: AudioObjectPropertyScope = kAudioObjectPropertyScopeInput;
pub(super) const OUTPUT: AudioObjectPropertyScope = kAudioObjectPropertyScopeOutput;
const FLOAT_BITS: u32 = 32;
/// How an `AudioHardwareIOProcStreamUsage` begins: with a pointer and the number of streams.
/// For each of them follows whether it is needed.
const USAGE: usize = size_of::<*const c_void>() + size_of::<u32>();

/// One side of a device: what it hears or what it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Side {
    pub(super) device: AudioObjectID,
    pub(super) scope: AudioObjectPropertyScope,
    /// Of all its streams together.
    pub(super) channels: u16,
    pub(super) rate: u32,
    /// How long sound takes between the device and the air.
    pub(super) latency: Duration,
}

impl Side {
    pub(super) fn of(
        device: AudioObjectID,
        scope: AudioObjectPropertyScope,
    ) -> Result<Self, Refused> {
        let mut channels = 0;
        let mut latency = 0;
        for stream in list(device, kAudioDevicePropertyStreams, scope)? {
            let format: AudioStreamBasicDescription =
                one(stream, kAudioStreamPropertyVirtualFormat, GLOBAL)?;
            // All devices have float, except one that a program took for itself.
            let is_float = format.mFormatFlags & kAudioFormatFlagIsFloat != 0
                && format.mBitsPerChannel == FLOAT_BITS;
            if !is_float {
                return Err(Refused(kAudioHardwareUnsupportedOperationError));
            }
            channels += format.mChannelsPerFrame;
            latency = latency.max(one(stream, kAudioStreamPropertyLatency, GLOBAL).unwrap_or(0));
        }
        if channels == 0 {
            return Err(Refused(kAudioHardwareUnsupportedOperationError));
        }

        let rate: f64 = one(device, kAudioDevicePropertyNominalSampleRate, GLOBAL)?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rates are whole numbers below a million"
        )]
        let rate = rate as u32;
        latency += one(device, kAudioDevicePropertyLatency, scope).unwrap_or(0);
        Ok(Self {
            device,
            scope,
            channels: u16::try_from(channels).unwrap_or(u16::MAX),
            rate: rate.max(1),
            latency: length(latency as usize, rate),
        })
    }

    /// Tells when the device goes or has another format.
    pub(super) fn listen(&self, signs: &Signs) -> Result<[Listener; 3], Refused> {
        let device = self.device;
        Ok([
            Listener::new(
                device,
                kAudioDevicePropertyDeviceIsAlive,
                GLOBAL,
                signs.teller(Sign::Gone),
            )?,
            Listener::new(
                device,
                kAudioDevicePropertyNominalSampleRate,
                GLOBAL,
                signs.teller(Sign::Changed),
            )?,
            Listener::new(
                device,
                kAudioDevicePropertyStreamConfiguration,
                self.scope,
                signs.teller(Sign::Changed),
            )?,
        ])
    }

    /// Calls `work` each time the device has or wants sound, on its own thread, until what is
    /// returned is gone.
    pub(super) fn run(
        &self,
        work: impl FnMut(Moment<'_>) + Send + 'static,
    ) -> Result<Running, Refused> {
        let work = Mutex::new(work);
        let side = *self;
        let block = RcBlock::new(
            move |_: NonNull<AudioTimeStamp>,
                  heard: NonNull<AudioBufferList>,
                  heard_at: NonNull<AudioTimeStamp>,
                  played: NonNull<AudioBufferList>,
                  played_at: NonNull<AudioTimeStamp>| {
                let is_input = side.scope == INPUT;
                let (buffers, at) = if is_input {
                    (heard, heard_at)
                } else {
                    (played, played_at)
                };
                #[expect(unsafe_code, reason = "Core Audio gives pointers")]
                // SAFETY: They are of this call, and nobody else uses them until it returns.
                let (buffers, at) = unsafe { (Buffers::of(buffers), at.as_ref()) };
                let distance = distance(at) + side.latency;
                // Core Audio calls it once at a time, so nobody ever waits here.
                if let Some(mut work) = work.try_lock() {
                    work(Moment { buffers, distance });
                }
            },
        );

        let mut id: AudioDeviceIOProcID = None;
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: The block may be called on any thread, Core Audio holds it as long as it may
        // call it, and the number is written before the call returns.
        done(unsafe {
            AudioDeviceCreateIOProcIDWithBlock(
                NonNull::from(&mut id),
                self.device,
                None,
                RcBlock::as_ptr(&block),
            )
        })?;
        let running = Running {
            device: self.device,
            id,
        };
        // A headset is one device. Whoever only plays must not turn its microphone on.
        if let Err(error) = running.leave_out(if self.scope == INPUT { OUTPUT } else { INPUT }) {
            tracing::debug!(%error, "both sides of a device are used");
        }
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: It is the number of above.
        done(unsafe { AudioDeviceStart(self.device, id) })?;
        Ok(running)
    }
}

/// A device that runs. Dropping it waits until it does not any more.
pub(super) struct Running {
    device: AudioObjectID,
    id: AudioDeviceIOProcID,
}

impl Running {
    /// Says that all streams of a side are not needed.
    fn leave_out(&self, scope: AudioObjectPropertyScope) -> Result<(), Refused> {
        let count = list(self.device, kAudioDevicePropertyStreams, scope)?.len();
        let Some(id) = self.id.filter(|_| count > 0) else {
            return Ok(());
        };

        let size = USAGE + count * size_of::<u32>();
        let mut usage = vec![0_u64; size.div_ceil(size_of::<u64>())];
        usage[0] = id as *const c_void as u64;
        usage[1] = count as u64;
        // The rest is zero: none is needed.
        let data = NonNull::from(&mut usage[..]).cast();
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: That is how the property looks in memory, on computers whose numbers begin
        // with their lowest byte, as those of Apple do.
        unsafe {
            set(
                self.device,
                kAudioDevicePropertyIOProcStreamUsage,
                scope,
                data,
                u32::try_from(size).unwrap_or(0),
            )
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "calls to Core Audio")]
        // SAFETY: It is the number Core Audio gave for this device, and is not used again.
        let result = unsafe {
            done(AudioDeviceStop(self.device, self.id))
                .and(done(AudioDeviceDestroyIOProcID(self.device, self.id)))
        };
        if let Err(error) = result {
            // One that was unplugged is not there any more.
            tracing::debug!(%error, "a device did not stop");
        }
    }
}

/// What a device has or wants at a moment.
pub(super) struct Moment<'a> {
    pub(super) buffers: Buffers<'a>,
    /// How long ago the first frame was heard, or how long until it is.
    pub(super) distance: Duration,
}

/// How far away a moment is, before or after now.
fn distance(at: &AudioTimeStamp) -> Duration {
    if !at.mFlags.contains(AudioTimeStampFlags::HostTimeValid) {
        return Duration::ZERO;
    }
    #[expect(unsafe_code, reason = "calls to Core Audio")]
    // SAFETY: They take and give numbers.
    let nanoseconds = unsafe {
        let now = AudioGetCurrentHostTime();
        AudioConvertHostTimeToNanos(now.abs_diff(at.mHostTime))
    };
    Duration::from_nanos(nanoseconds)
}

/// The memory of a device: one piece for each of its streams, each with channels of its own.
pub(super) struct Buffers<'a>(&'a mut [AudioBuffer]);

impl Buffers<'_> {
    /// # Safety
    ///
    /// The list has to be valid for as long as what is returned, and nobody else may use it.
    #[expect(unsafe_code, reason = "Core Audio gives a pointer")]
    unsafe fn of(list: NonNull<AudioBufferList>) -> Self {
        // SAFETY: The caller says that it is valid. As many buffers follow as it says, though
        // its type has one.
        unsafe {
            let count = (*list.as_ptr()).mNumberBuffers as usize;
            let first = (&raw mut (*list.as_ptr()).mBuffers).cast();
            Self(std::slice::from_raw_parts_mut(first, count))
        }
    }

    /// The samples of each stream, and how many channels it has.
    fn streams(&mut self) -> impl Iterator<Item = (&mut [f32], usize)> {
        self.0.iter_mut().map(|buffer| {
            let count = buffer.mDataByteSize as usize / size_of::<f32>();
            // A stream that is not needed has no memory.
            let samples = match NonNull::new(buffer.mData.cast::<f32>()) {
                #[expect(unsafe_code, reason = "Core Audio gives a pointer")]
                // SAFETY: It says that so much is there, and it was looked at before that it
                // is float.
                Some(data) => unsafe { std::slice::from_raw_parts_mut(data.as_ptr(), count) },
                None => &mut [],
            };
            (samples, buffer.mNumberChannels.max(1) as usize)
        })
    }

    /// How many frames there are.
    pub(super) fn frames(&mut self) -> usize {
        self.streams()
            .map(|(samples, channels)| samples.len() / channels)
            .max()
            .unwrap_or(0)
    }

    /// Writes all channels of each moment after each other.
    pub(super) fn read(&mut self, channels: usize, into: &mut Vec<f32>) {
        into.clear();
        into.resize(self.frames() * channels, 0.0);
        let mut first = 0;
        for (samples, count) in self.streams() {
            for (from, to) in samples
                .chunks_exact(count)
                .zip(into.chunks_exact_mut(channels))
            {
                for (from, to) in from.iter().zip(to.iter_mut().skip(first)) {
                    *to = *from;
                }
            }
            first += count;
        }
    }

    /// Writes frames to some channels, and silence to all others.
    pub(super) fn write(&mut self, frames: &[f32], places: &[usize]) {
        let mut first = 0;
        for (samples, count) in self.streams() {
            samples.fill(0.0);
            for (from, to) in frames
                .chunks_exact(places.len().max(1))
                .zip(samples.chunks_exact_mut(count))
            {
                for (sample, place) in from.iter().zip(places) {
                    let place = place.checked_sub(first).and_then(|place| to.get_mut(place));
                    if let Some(to) = place {
                        *to = *sample;
                    }
                }
            }
            first += count;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(samples: &mut [f32], channels: u32) -> AudioBuffer {
        AudioBuffer {
            mNumberChannels: channels,
            mDataByteSize: u32::try_from(size_of_val(samples)).unwrap(),
            mData: samples.as_mut_ptr().cast(),
        }
    }

    #[test]
    fn streams_become_one_row_of_channels() {
        let (mut one, mut two) = ([1.0, 2.0], [10.0, 11.0, 20.0, 21.0]);
        let mut buffers = [buffer(&mut one, 1), buffer(&mut two, 2)];
        let mut all = Vec::new();
        Buffers(&mut buffers).read(3, &mut all);

        assert_eq!(all, [1.0, 10.0, 11.0, 2.0, 20.0, 21.0]);
    }

    #[test]
    fn sound_goes_to_the_channels_that_are_left_and_right() {
        let (mut one, mut two) = ([9.0; 2], [9.0; 4]);
        let mut buffers = [buffer(&mut one, 1), buffer(&mut two, 2)];
        Buffers(&mut buffers).write(&[1.0, 2.0, 3.0, 4.0], &[2, 1]);

        assert_eq!(one, [0.0; 2]);
        assert_eq!(two, [2.0, 1.0, 4.0, 3.0]);
    }
}
