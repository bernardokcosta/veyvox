//! Time, sleep and priority on Windows.

use std::{ffi::c_void, mem::size_of, time::Duration};

use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            Power::{
                DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING,
                PowerCreateRequest, PowerRegisterSuspendResumeNotification,
                PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
                PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
                PowerUnregisterSuspendResumeNotification,
            },
            SystemInformation::GetTickCount64,
            SystemServices::GUID_CONSOLE_DISPLAY_STATE,
            Threading::{
                ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess,
                POWER_REQUEST_CONTEXT_SIMPLE_STRING, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
                ProcessPowerThrottling, REASON_CONTEXT, REASON_CONTEXT_0, SetPriorityClass,
                SetProcessInformation,
            },
        },
        UI::WindowsAndMessaging::{
            DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE,
        },
    },
    core::{HSTRING, Owned, PWSTR},
};

use crate::power::Power;

pub(crate) fn uptime() -> Duration {
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: It takes nothing.
    let milliseconds = unsafe { GetTickCount64() };
    Duration::from_millis(milliseconds)
}

/// Above normal needs no administrator and leaves the computer usable. Without the second
/// part Windows slows down a program whose window nobody sees, timers and all.
pub(crate) fn raise_priority() {
    let slowed =
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: slowed,
        StateMask: 0,
    };
    #[expect(unsafe_code, reason = "three calls to Windows")]
    #[expect(clippy::cast_possible_truncation, reason = "it is twelve bytes")]
    // SAFETY: The handle is this process itself and always there. `state` lives longer than
    // the call, and its size is right.
    let results = unsafe {
        let process = GetCurrentProcess();
        [
            SetPriorityClass(process, ABOVE_NORMAL_PRIORITY_CLASS),
            SetProcessInformation(
                process,
                ProcessPowerThrottling,
                (&raw const state).cast(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            ),
        ]
    };
    for error in results.into_iter().filter_map(Result::err) {
        tracing::warn!(%error, "Windows may slow down the app");
    }
}

/// Keeps the screen on while it is there.
pub(crate) struct Awake {
    _request: Owned<HANDLE>,
}

pub(crate) fn keep_awake(why: &str) -> windows::core::Result<Awake> {
    /// `POWER_REQUEST_CONTEXT_VERSION`: there is only this one.
    const VERSION: u32 = 0;
    let mut why = HSTRING::from(why).to_vec();
    why.push(0);
    let context = REASON_CONTEXT {
        Version: VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: PWSTR(why.as_mut_ptr()),
        },
    };
    #[expect(unsafe_code, reason = "three calls to Windows")]
    // SAFETY: Windows copies the text, which ends with a zero. The handle is a new one that
    // nobody else closes.
    unsafe {
        let request = Owned::new(PowerCreateRequest(&raw const context)?);
        PowerSetRequest(*request, PowerRequestDisplayRequired)?;
        PowerSetRequest(*request, PowerRequestSystemRequired)?;
        Ok(Awake { _request: request })
    }
}

/// What Windows says of screens that are off. They can also be on, or on but not as bright.
const SCREENS_OFF: u8 = 0;

type Tell = Box<dyn Fn(Power) + Send + Sync>;

/// Windows calls until this is dropped.
pub(crate) struct Watch {
    sleep: HPOWERNOTIFY,
    /// Without it nobody hears of dark screens, and everything else goes on.
    screens: Option<HPOWERNOTIFY>,
    tell: *mut Tell,
}

pub(crate) fn watch(tell: Tell) -> windows::core::Result<Watch> {
    // A thin pointer, for Windows to give back.
    let tell = Box::into_raw(Box::new(tell));
    let mut watch = Watch {
        sleep: HPOWERNOTIFY::default(),
        screens: None,
        tell,
    };
    let recipient = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(hear),
        Context: tell.cast(),
    };
    let mut handle = std::ptr::null_mut();
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: Windows copies the parameters. What they point to is there until the watch
    // is dropped, which first ends the calls.
    let result = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw const recipient).cast_mut().cast()),
            &raw mut handle,
        )
    };
    result.ok()?;
    watch.sleep = HPOWERNOTIFY(handle as isize);

    let mut handle = std::ptr::null_mut();
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: as above. It tells at once how the screens are now.
    let result = unsafe {
        PowerSettingRegisterNotification(
            std::ptr::from_ref(&GUID_CONSOLE_DISPLAY_STATE),
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw const recipient).cast_mut().cast()),
            &raw mut handle,
        )
    };
    match result.ok() {
        Ok(()) => watch.screens = Some(HPOWERNOTIFY(handle as isize)),
        Err(error) => tracing::warn!(%error, "nobody tells when the screens go dark"),
    }
    Ok(watch)
}

impl Drop for Watch {
    fn drop(&mut self) {
        #[expect(
            unsafe_code,
            reason = "a call to Windows, and what it was given comes back"
        )]
        // SAFETY: Windows waits for calls that go on before it returns, so nobody uses
        // `tell` any more. It came from a box and is freed only here.
        unsafe {
            if self.sleep != HPOWERNOTIFY::default() {
                let _ = PowerUnregisterSuspendResumeNotification(self.sleep);
            }
            if let Some(screens) = self.screens {
                let _ = PowerSettingUnregisterNotification(screens);
            }
            drop(Box::from_raw(self.tell));
        }
    }
}

#[expect(unsafe_code, reason = "Windows calls it")]
unsafe extern "system" fn hear(context: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    let power = match kind {
        PBT_APMSUSPEND => Power::Sleeps,
        PBT_APMRESUMEAUTOMATIC => Power::Woke,
        PBT_POWERSETTINGCHANGE if !setting.is_null() => {
            // SAFETY: With this kind Windows gives a setting, which is there until this returns.
            let setting = unsafe { &*setting.cast::<POWERBROADCAST_SETTING>() };
            if setting.PowerSetting != GUID_CONSOLE_DISPLAY_STATE {
                return 0;
            }
            // Its first byte is all of a small number.
            if setting.Data[0] == SCREENS_OFF {
                Power::Dark
            } else {
                Power::Lit
            }
        }
        _ => return 0,
    };
    // SAFETY: It is the `Tell` that `watch` gave, which outlives the calls.
    let tell = unsafe { &*context.cast::<Tell>() };
    tell(power);
    0
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn sleep_and_waking_are_told_and_nothing_else() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell: Tell = {
            let told = Arc::clone(&told);
            Box::new(move |power| told.lock().unwrap().push(power))
        };
        for kind in [PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC, 7] {
            #[expect(unsafe_code, reason = "as Windows calls it")]
            // SAFETY: `tell` is what the function expects, and lives longer than the call.
            unsafe {
                hear((&raw const tell).cast(), kind, std::ptr::null());
            }
        }

        assert_eq!(*told.lock().unwrap(), [Power::Sleeps, Power::Woke]);
    }

    #[test]
    fn screens_that_go_dark_are_told() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell: Tell = {
            let told = Arc::clone(&told);
            Box::new(move |power| told.lock().unwrap().push(power))
        };
        let other = windows::core::GUID::from_u128(1);
        for (of, state) in [
            (GUID_CONSOLE_DISPLAY_STATE, 0),
            (GUID_CONSOLE_DISPLAY_STATE, 1),
            (GUID_CONSOLE_DISPLAY_STATE, 2),
            (other, 0),
        ] {
            let setting = POWERBROADCAST_SETTING {
                PowerSetting: of,
                DataLength: 4,
                Data: [state],
            };
            #[expect(unsafe_code, reason = "as Windows calls it")]
            // SAFETY: both are what the function expects, and live longer than the call.
            unsafe {
                hear(
                    (&raw const tell).cast(),
                    PBT_POWERSETTINGCHANGE,
                    (&raw const setting).cast(),
                );
            }
        }

        assert_eq!(*told.lock().unwrap(), [Power::Dark, Power::Lit, Power::Lit]);
    }

    #[tokio::test]
    async fn windows_says_at_once_how_the_screens_are() {
        let (tell, told) = std::sync::mpsc::channel();
        let _watch = watch(Box::new(move |power| {
            let _ = tell.send(power);
        }));

        let first = told.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(first, Power::Lit | Power::Dark));
    }
}
