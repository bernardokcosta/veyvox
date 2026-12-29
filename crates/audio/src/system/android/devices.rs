//! Which devices there are, and which one a call uses.

use std::sync::mpsc::channel;

use parking_lot::Mutex;
use veyvox_java::{Permission, Question, SoundDevice, Told, bridge};

use crate::{
    Problem,
    devices::{Device, Devices, SETTLED},
    worker::Stop,
};

fn all() -> Result<Vec<SoundDevice>, Problem> {
    bridge::ask(&Question::SoundDevices).ok_or(Problem::Failed)
}

pub(crate) fn devices() -> Result<Devices, Problem> {
    let (microphones, speakers) = all()?.into_iter().partition(|device| device.hears);
    let side = |devices: Vec<SoundDevice>| {
        let each = devices.into_iter().map(|device| Device {
            id: device.key,
            name: device.name,
            is_default: device.is_default,
        });
        each.collect()
    };
    Ok(Devices {
        microphones: side(microphones),
        speakers: side(speakers),
    })
}

/// Calls `changed` whenever something may be different, also at once, until it is stopped.
pub(crate) fn watch(stop: &Stop, changed: &mut dyn FnMut()) -> Result<(), Problem> {
    let (tell, told) = channel();
    let _listening = bridge::listen({
        let tell = tell.clone();
        move |news| {
            if *news == Told::SoundDevices {
                // Nobody looks any more once it is stopped.
                let _ = tell.send(());
            }
        }
    });
    let _waking = stop.waking(move || {
        // As above.
        let _ = tell.send(());
    });
    while !stop.is_wanted() {
        // The first time there may have been a change before this listened.
        changed();
        if told.recv().is_err() {
            return Err(Problem::Failed);
        }
        stop.pause(SETTLED);
        // What came meanwhile is seen now.
        while told.try_recv().is_ok() {}
    }
    Ok(())
}

/// How Android numbers a device at the moment.
pub(super) fn number_of(key: &str, hears: bool) -> Option<i32> {
    let mut all = all().ok()?.into_iter();
    all.find(|device| device.hears == hears && device.key == key)
        .map(|device| device.id)
}

/// Asks the person if nobody did yet, and waits for the answer.
pub(super) fn may_hear() -> bool {
    bridge::ask(&Question::Allow {
        permission: Permission::Microphone,
    })
    .unwrap_or(false)
}

/// Sends the sound of calls to these speakers, or to those that the phone finds best.
pub(super) fn send_calls_to(speakers: Option<&str>) {
    bridge::order(&Question::CallSound {
        is_on: true,
        speakers,
    });
}

/// How much of a call is open.
static OPEN: Mutex<u32> = Mutex::new(0);

/// As long as one exists, the phone is in a call: the keys for the volume change that of the
/// call, and it hears itself less.
pub(super) struct InCall;

impl InCall {
    pub(super) fn begin() -> Self {
        let mut open = OPEN.lock();
        *open += 1;
        if *open == 1 {
            send_calls_to(None);
        }
        Self
    }
}

impl Drop for InCall {
    fn drop(&mut self) {
        let mut open = OPEN.lock();
        *open -= 1;
        if *open == 0 {
            bridge::order(&Question::CallSound {
                is_on: false,
                speakers: None,
            });
        }
    }
}
