//! What Windows calls, on threads of its own.

use std::sync::{Arc, mpsc::Sender};

use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE, EDataFlow, ERole, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IMMNotificationClient,
            IMMNotificationClient_Impl,
        },
    },
    core::{PCWSTR, Ref, Result, implement},
};

use super::{devices::ROLE, event::Event};

/// Sets an event when devices change, or only when the default one of a kind does.
pub(super) fn notifier(default_of: Option<EDataFlow>, event: Arc<Event>) -> IMMNotificationClient {
    Notifier { default_of, event }.into()
}

#[implement(IMMNotificationClient)]
struct Notifier {
    default_of: Option<EDataFlow>,
    event: Arc<Event>,
}

impl Notifier {
    fn any(&self) {
        if self.default_of.is_none() {
            self.event.set();
        }
    }
}

impl IMMNotificationClient_Impl for Notifier_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.any();
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.any();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.any();
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if role == ROLE && self.default_of.is_none_or(|of| of == flow) {
            self.event.set();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        if *key == PKEY_Device_FriendlyName {
            self.any();
        }
        Ok(())
    }
}

/// Tells when something that was asked for is opened, or cannot be.
pub(super) fn completion(tell: Sender<()>) -> IActivateAudioInterfaceCompletionHandler {
    Completion(tell).into()
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        // Nobody listens any more if it took too long.
        let _ = self.0.send(());
        Ok(())
    }
}
