//! Devices of Windows, through WASAPI.
//!
//! Devices are shared with other programs and tell with an event when they have or want
//! sound. What Windows would do for calls is not asked for: a stream of its communications
//! kind makes it turn down everything else that plays.

#[expect(
    unsafe_code,
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "written by `implement`"
)]
mod callbacks;
mod capture;
mod client;
mod devices;
mod event;
mod loopback;
mod render;

use std::sync::OnceLock;

use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND, HANDLE},
        Media::Audio::{
            AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_RESOURCES_INVALIDATED,
        },
        System::{
            Com::CoIncrementMTAUsage,
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW},
        },
    },
    core::{Error, HRESULT, w},
};

use crate::{
    Problem,
    loopback::{HearAll, ProcessId},
    microphone::Hear,
    speakers::{Fill, Purpose},
    worker::Stream,
};

pub(crate) use devices::{devices, watch};

pub(crate) fn microphone(device: Option<String>, hear: Hear) -> impl Stream {
    capture::Capture::new(device, hear)
}

/// It makes no difference here what they are for.
pub(crate) fn speakers(device: Option<String>, _: Purpose, fill: Fill) -> impl Stream {
    render::Render::new(device, fill)
}

pub(crate) fn loopback(without: ProcessId, hear: HearAll) -> impl Stream {
    loopback::Everything::new(without, hear)
}

/// Makes COM usable on every thread of the program that did not choose how to use it.
fn use_com() {
    static USED: OnceLock<()> = OnceLock::new();
    USED.get_or_init(|| {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing. What it gives is only needed to undo it, which never
        // happens.
        let result = unsafe { CoIncrementMTAUsage() };
        if let Err(error) = result {
            tracing::error!(%error, "COM cannot be used");
        }
    });
}

/// What an error of Windows means for whoever wanted the device.
fn problem(error: &Error) -> Problem {
    let problem = match error.code() {
        E_ACCESSDENIED => Problem::Denied,
        AUDCLNT_E_DEVICE_IN_USE => Problem::Busy,
        AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => Problem::Missing,
        code if code == HRESULT::from_win32(ERROR_NOT_FOUND.0) => Problem::Missing,
        _ => Problem::Failed,
    };
    tracing::debug!(%error, ?problem, "a device failed");
    problem
}

/// As long as it exists, its thread is preferred to all that is not sound.
#[derive(Debug)]
struct Preferred(HANDLE);

impl Preferred {
    fn new() -> Option<Self> {
        let mut task = 0;
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The name is static and the number is written before the call returns.
        let handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &raw mut task) };
        handle
            .inspect_err(|error| tracing::warn!(%error, "sound is not preferred"))
            .ok()
            .map(Self)
    }
}

impl Drop for Preferred {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The handle is the one Windows gave to this thread, and is not used again.
        let result = unsafe { AvRevertMmThreadCharacteristics(self.0) };
        if let Err(error) = result {
            tracing::debug!(%error, "a thread stays preferred");
        }
    }
}

/// The clock sound is stamped with, in units of 100 ns.
#[derive(Debug, Clone, Copy)]
struct Clock {
    per_second: i64,
}

/// Units of the clock in a second.
const UNITS: u64 = 10_000_000;

impl Clock {
    fn new() -> Self {
        let mut per_second = 0;
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The number is written before the call returns.
        let result = unsafe { QueryPerformanceFrequency(&raw mut per_second) };
        if result.is_err() {
            per_second = 0;
        }
        Self { per_second }
    }

    fn now(self) -> u64 {
        let mut ticks = 0;
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The number is written before the call returns.
        let result = unsafe { QueryPerformanceCounter(&raw mut ticks) };
        if result.is_err() {
            return 0;
        }
        let units = i128::from(ticks) * i128::from(UNITS) / i128::from(self.per_second.max(1));
        u64::try_from(units).unwrap_or(0)
    }
}
