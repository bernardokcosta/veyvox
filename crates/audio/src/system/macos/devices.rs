//! Which devices there are, and when that changes.

use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyScope, AudioObjectPropertySelector,
    kAudioDevicePropertyDeviceUID, kAudioDevicePropertyStreams, kAudioHardwareBadDeviceError,
    kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyName,
};

use super::{
    Sign, Signs,
    device::{INPUT, OUTPUT},
    object::{GLOBAL, Listener, Refused, SYSTEM, list, one, text},
    problem,
    tap::OWN,
};
use crate::{
    Problem,
    devices::{Device, Devices, SETTLED},
    worker::Stop,
};

pub(crate) fn devices() -> Result<Devices, Problem> {
    let list = || {
        let all = list(SYSTEM, kAudioHardwarePropertyDevices, GLOBAL)?;
        Ok(Devices {
            microphones: side(&all, INPUT),
            speakers: side(&all, OUTPUT),
        })
    };
    list().map_err(problem)
}

/// Calls `changed` whenever something may be different, also at once, until it is stopped.
pub(crate) fn watch(stop: &Stop, changed: &mut dyn FnMut()) -> Result<(), Problem> {
    let signs = Signs::new();
    let listen = |selector| Listener::new(SYSTEM, selector, GLOBAL, signs.teller(Sign::Changed));
    let listeners = [
        kAudioHardwarePropertyDevices,
        kAudioHardwarePropertyDefaultInputDevice,
        kAudioHardwarePropertyDefaultOutputDevice,
    ]
    .map(listen);
    for listener in &listeners {
        if let Err(error) = listener {
            return Err(problem(*error));
        }
    }

    let _waking = signs.until(stop);
    while !stop.is_wanted() {
        // The first time there may have been a change before this listened.
        changed();
        // It cannot fail: this has a sender itself.
        let _ = signs.told.recv();
        stop.pause(SETTLED);
        // What came meanwhile is seen now.
        while signs.told.try_recv().is_ok() {}
    }
    Ok(())
}

/// The property that says which device the system uses.
pub(super) const fn default_of(scope: AudioObjectPropertyScope) -> AudioObjectPropertySelector {
    if scope == INPUT {
        kAudioHardwarePropertyDefaultInputDevice
    } else {
        kAudioHardwarePropertyDefaultOutputDevice
    }
}

/// The device with this id, or the one of the system.
pub(super) fn device(
    id: Option<&str>,
    scope: AudioObjectPropertyScope,
) -> Result<AudioObjectID, Refused> {
    let found = match id {
        None => Some(one(SYSTEM, default_of(scope), GLOBAL)?),
        Some(id) => list(SYSTEM, kAudioHardwarePropertyDevices, GLOBAL)?
            .into_iter()
            .find(|device| text(*device, kAudioDevicePropertyDeviceUID).is_ok_and(|of| of == id)),
    };
    // Number 0 is no device.
    found
        .filter(|device| *device != 0 && has(*device, scope))
        .ok_or(Refused(kAudioHardwareBadDeviceError))
}

fn has(device: AudioObjectID, scope: AudioObjectPropertyScope) -> bool {
    list(device, kAudioDevicePropertyStreams, scope).is_ok_and(|streams| !streams.is_empty())
}

fn side(all: &[AudioObjectID], scope: AudioObjectPropertyScope) -> Vec<Device> {
    let default = one(SYSTEM, default_of(scope), GLOBAL).ok();
    all.iter()
        .filter(|device| has(**device, scope))
        .filter_map(|device| {
            // One can go while it is described. The others are still there.
            let id = text(*device, kAudioDevicePropertyDeviceUID).ok()?;
            let name = text(*device, kAudioObjectPropertyName).ok()?;
            Some(Device {
                id,
                name,
                is_default: default == Some(*device),
            })
        })
        .filter(|device| !device.id.starts_with(OWN))
        .collect()
}
