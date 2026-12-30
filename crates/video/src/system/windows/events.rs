//! What an encoder says while it works.

use std::sync::Arc;

use windows::{
    Win32::{
        Foundation::E_NOTIMPL,
        Media::MediaFoundation::{
            IMFAsyncCallback, IMFAsyncCallback_Impl, IMFAsyncResult, IMFMediaEventGenerator,
            METransformHaveOutput, METransformNeedInput, MF_E_SHUTDOWN,
        },
    },
    core::{Ref, Result, implement},
};

use crate::inbox::Inbox;

/// Brings what an encoder says to the inbox until the encoder is shut down.
pub(super) fn listen(encoder: IMFMediaEventGenerator, inbox: Arc<Inbox>) -> Result<()> {
    let first = encoder.clone();
    let events: IMFAsyncCallback = Events { encoder, inbox }.into();
    // SAFETY: both are kept by Media Foundation for as long as it needs them.
    unsafe { first.BeginGetEvent(&events, None) }
}

#[implement(IMFAsyncCallback)]
struct Events {
    encoder: IMFMediaEventGenerator,
    inbox: Arc<Inbox>,
}

impl Events_Impl {
    fn next(&self, result: &Ref<IMFAsyncResult>) -> Result<()> {
        // SAFETY: the result is of the call that asked for this event.
        let kind = unsafe { self.encoder.EndGetEvent(result.as_ref())?.GetType()? };
        if kind == METransformNeedInput.0.cast_unsigned() {
            self.inbox.want();
        } else if kind == METransformHaveOutput.0.cast_unsigned() {
            self.inbox.made();
        }
        let again: IMFAsyncCallback = windows::core::IUnknownImpl::to_interface(self);
        // SAFETY: as in `listen`.
        unsafe { self.encoder.BeginGetEvent(&again, None) }
    }
}

impl IMFAsyncCallback_Impl for Events_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> Result<()> {
        // Then it is called as the system finds best.
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> Result<()> {
        if let Err(error) = self.next(&result)
            && error.code() != MF_E_SHUTDOWN
        {
            self.inbox.fail(error.to_string());
        }
        Ok(())
    }
}
