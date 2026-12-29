//! Which devices Windows has, and when that changes.

use std::{sync::Arc, time::Duration};

use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{E_INVALIDARG, ERROR_NOT_FOUND},
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator,
            IMMNotificationClient, MMDeviceEnumerator, eCapture, eConsole, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
    },
    core::{Error, HSTRING, PWSTR, Result},
};

use super::{
    callbacks::notifier,
    event::{Event, wait},
    problem, use_com,
};
use crate::{
    Problem,
    devices::{Device, Devices, SETTLED},
    worker::Stop,
};

/// Which of the defaults of Windows is used. The one for calls would make it turn down
/// everything else.
pub(super) const ROLE: ERole = eConsole;

pub(crate) fn devices() -> std::result::Result<Devices, Problem> {
    let list = || {
        let all = enumerator()?;
        Ok(Devices {
            microphones: list(&all, eCapture)?,
            speakers: list(&all, eRender)?,
        })
    };
    list().map_err(|error| problem(&error))
}

/// Calls `changed` whenever something may be different, also at once, until it is stopped.
pub(crate) fn watch(stop: &Stop, changed: &mut dyn FnMut()) -> std::result::Result<(), Problem> {
    let mut watch = || {
        let event = Event::new()?;
        let _notices = Notices::new(None, &event)?;
        let wake = Arc::clone(&event);
        let _waking = stop.waking(move || wake.set());
        while !stop.is_wanted() {
            // The first time there may have been a change before this watched.
            changed();
            wait([&*event], Duration::MAX)?;
            stop.pause(SETTLED);
            // What came meanwhile is seen now.
            wait([&*event], Duration::ZERO)?;
        }
        Ok(())
    };
    watch().map_err(|error| problem(&error))
}

/// The microphone or the speakers with this id, or those of the system.
pub(super) fn device(flow: EDataFlow, id: Option<&str>) -> Result<IMMDevice> {
    let all = enumerator()?;
    let Some(id) = id else {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes only numbers.
        return unsafe { all.GetDefaultAudioEndpoint(flow, ROLE) };
    };

    let missing = || Error::from_hresult(ERROR_NOT_FOUND.to_hresult());
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: The id is a string that lives longer than the call.
    let (device, state) = unsafe {
        let device = all.GetDevice(&HSTRING::from(id)).map_err(|error| {
            // One that never was an id of this computer.
            if error.code() == E_INVALIDARG {
                missing()
            } else {
                error
            }
        })?;
        let state = device.GetState()?;
        (device, state)
    };
    if state == DEVICE_STATE_ACTIVE {
        Ok(device)
    } else {
        Err(missing())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    use_com();
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: COM can be used, see above, and the class is static.
    unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

fn list(all: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<Device>> {
    // There is none if there are no devices.
    let default = device(flow, None).and_then(|device| id(&device)).ok();
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: They take only numbers.
    let (found, count) = unsafe {
        let found = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let count = found.GetCount()?;
        (found, count)
    };
    let describe = |index| {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes only a number.
        let device = unsafe { found.Item(index) }?;
        let id = id(&device)?;
        Ok(Device {
            name: name(&device)?,
            is_default: default.as_ref() == Some(&id),
            id,
        })
    };
    // One can go while it is described. The others are still there.
    let known = (0..count).map(describe).filter_map(|device: Result<_>| {
        device
            .inspect_err(|error| tracing::debug!(%error, "a device has no name"))
            .ok()
    });
    Ok(known.collect())
}

fn id(device: &IMMDevice) -> Result<String> {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: It takes nothing.
    let id = unsafe { device.GetId() }?;
    Ok(owned(id))
}

fn name(device: &IMMDevice) -> Result<String> {
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: The key is static, and what comes back frees itself.
    let name = unsafe {
        device
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_Device_FriendlyName)?
    };
    Ok(name.to_string())
}

/// Copies a string of Windows and frees it.
fn owned(text: PWSTR) -> String {
    #[expect(unsafe_code, reason = "a string of Windows")]
    // SAFETY: Windows gave it to be freed by whoever gets it, it ends with a zero, and it is
    // not used after that.
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

/// As long as they exist, an event is set when devices change.
pub(super) struct Notices {
    all: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Notices {
    /// For everything, or only for another default of one kind.
    pub(super) fn new(default_of: Option<EDataFlow>, event: &Arc<Event>) -> Result<Self> {
        let all = enumerator()?;
        let client = notifier(default_of, Arc::clone(event));
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Windows may call the client until it is told not to, see below, and until
        // then it exists.
        unsafe { all.RegisterEndpointNotificationCallback(&client) }?;
        Ok(Self { all, client })
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It is the client that was registered.
        let result = unsafe {
            self.all
                .UnregisterEndpointNotificationCallback(&self.client)
        };
        if let Err(error) = result {
            tracing::debug!(%error, "changes of devices are still told");
        }
    }
}
