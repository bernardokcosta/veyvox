//! Time, sleep and priority on macOS.

use std::{ptr::NonNull, sync::Arc, time::Duration};

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSActivityOptions, NSNotification, NSNotificationCenter, NSProcessInfo, NSString,
};
use rustix::time::{ClockId, clock_gettime};

use crate::power::Power;

/// This clock goes on while a Mac sleeps, unlike the one of Linux with the same name.
pub(crate) fn uptime() -> Duration {
    let time = clock_gettime(ClockId::Monotonic);
    let seconds = u64::try_from(time.tv_sec).unwrap_or_default();
    Duration::new(seconds, u32::try_from(time.tv_nsec).unwrap_or_default())
}

/// Nobody but an administrator can raise it. But macOS slows down an app that nobody sees,
/// and is asked not to: calls go on and messages come. The computer sleeps as always.
pub(crate) fn raise_priority() {
    let how = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
    let why = NSString::from_str("Calls and messages");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(how, &why);
    // It ends with the program.
    let _ = Retained::into_raw(activity);
}

/// Keeps the screen on while it is there.
pub(crate) struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Drop for Awake {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: It is what the system gave for an activity that did not end yet.
        unsafe {
            NSProcessInfo::processInfo().endActivity(&self.0);
        }
    }
}

#[expect(clippy::unnecessary_wraps, reason = "other systems can refuse")]
pub(crate) fn keep_awake(why: &str) -> Result<Awake, std::convert::Infallible> {
    let how = NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled;
    let why = NSString::from_str(why);
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(how, &why);
    Ok(Awake(activity))
}

/// The system tells until this is dropped.
pub(crate) struct Watch {
    center: Retained<NSNotificationCenter>,
    observers: [Retained<ProtocolObject<dyn NSObjectProtocol>>; 2],
}

impl Drop for Watch {
    fn drop(&mut self) {
        for observer in &self.observers {
            #[expect(unsafe_code, reason = "a call to macOS")]
            // SAFETY: It is what this center returned for the observer.
            unsafe {
                self.center.removeObserver(observer.as_ref());
            }
        }
    }
}

#[expect(clippy::unnecessary_wraps, reason = "other systems can refuse")]
pub(crate) fn watch(
    tell: Box<dyn Fn(Power) + Send + Sync>,
) -> Result<Watch, std::convert::Infallible> {
    let tell: Arc<dyn Fn(Power) + Send + Sync> = tell.into();
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    #[expect(unsafe_code, reason = "names that macOS keeps")]
    // SAFETY: They are there from the start and never change.
    let names = unsafe {
        [
            (NSWorkspaceWillSleepNotification, Power::Sleeps),
            (NSWorkspaceDidWakeNotification, Power::Woke),
        ]
    };
    let observers = names.map(|(name, power)| {
        let tell = Arc::clone(&tell);
        let block = RcBlock::new(move |_: NonNull<NSNotification>| tell(power));
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: What is told can be told from any thread.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        }
    });
    Ok(Watch { center, observers })
}
