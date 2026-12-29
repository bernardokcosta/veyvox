//! What threads wait for.

use std::{sync::Arc, time::Duration};

use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects},
};

/// Wakes one thread that waits for it, and is over then.
#[derive(Debug)]
pub(super) struct Event(HANDLE);

#[expect(unsafe_code, reason = "a handle is only a number")]
// SAFETY: Windows lets every thread use an event, also at the same time.
unsafe impl Send for Event {}
#[expect(unsafe_code, reason = "a handle is only a number")]
// SAFETY: See above.
unsafe impl Sync for Event {}

impl Event {
    pub(super) fn new() -> windows::core::Result<Arc<Self>> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Neither attributes nor a name are given.
        let handle = unsafe { CreateEventW(None, false, false, None) }?;
        Ok(Arc::new(Self(handle)))
    }

    pub(super) fn set(&self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The handle is open as long as this exists.
        let result = unsafe { SetEvent(self.0) };
        if let Err(error) = result {
            tracing::error!(%error, "a thread of a device is not woken");
        }
    }

    /// For Windows, which sets it while it has it.
    pub(super) const fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Nobody has it any more.
        let result = unsafe { CloseHandle(self.0) };
        if let Err(error) = result {
            tracing::debug!(%error, "an event stays open");
        }
    }
}

/// Waits for the first of some events, and gives its place. `None` if none came in time.
pub(super) fn wait<const N: usize>(
    events: [&Event; N],
    time: Duration,
) -> windows::core::Result<Option<usize>> {
    let handles = events.map(Event::handle);
    let time = u32::try_from(time.as_millis()).unwrap_or(u32::MAX);
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: The events are borrowed, so their handles stay open.
    let result = unsafe { WaitForMultipleObjects(&handles, false, time) };
    if result == WAIT_FAILED {
        return Err(windows::core::Error::from_thread());
    }
    let place = result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    Ok((place < N).then_some(place))
}
