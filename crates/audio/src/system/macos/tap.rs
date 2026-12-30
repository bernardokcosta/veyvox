//! Taps into what programs play. macOS has them since 14.2, and they work since 14.4.

use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
    sync::atomic::{AtomicU32, Ordering},
};

use objc2::{AnyThread, available, rc::Retained};
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareDestroyAggregateDevice, AudioObjectID,
    CATapDescription, CATapMuteBehavior, kAudioAggregateDeviceIsPrivateKey,
    kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioSubTapDriftCompensationKey,
    kAudioSubTapUIDKey,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSNumber, NSString};

use super::object::{Refused, done};

/// How the ids of our own devices begin. Other programs do not see them.
pub(super) const OWN: &str = "veyvox-tap-";

type Create = unsafe extern "C-unwind" fn(&CATapDescription, NonNull<AudioObjectID>) -> i32;
type Destroy = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// The functions of a system that has them. A program that links to them does not start on
/// one that does not.
#[derive(Clone, Copy)]
pub(super) struct Functions {
    create: Create,
    destroy: Destroy,
}

impl Functions {
    pub(super) fn find() -> Option<Self> {
        if !available!(macos = 14.4) {
            return None;
        }
        let create = symbol(c"AudioHardwareCreateProcessTap")?;
        let destroy = symbol(c"AudioHardwareDestroyProcessTap")?;
        #[expect(unsafe_code, reason = "functions that are found by name")]
        // SAFETY: That is how `AudioHardwareTapping.h` declares them.
        let functions = unsafe {
            Self {
                create: std::mem::transmute::<NonNull<c_void>, Create>(create),
                destroy: std::mem::transmute::<NonNull<c_void>, Destroy>(destroy),
            }
        };
        Some(functions)
    }
}

fn symbol(name: &CStr) -> Option<NonNull<c_void>> {
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: The name ends with a zero.
    NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
}

/// A device that hears what all programs play, except some.
pub(super) struct Tap {
    functions: Functions,
    source: AudioObjectID,
    pub(super) device: AudioObjectID,
}

impl Tap {
    /// Leaves out programs by the numbers Core Audio has for them.
    pub(super) fn new(functions: Functions, without: &[AudioObjectID]) -> Result<Self, Refused> {
        let (description, id) = describe(without);
        let mut tap = Self {
            functions,
            source: 0,
            device: 0,
        };
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: The number is written before the call returns.
        done(unsafe { (functions.create)(&description, NonNull::from(&mut tap.source)) })?;

        let device = device_of(&id);
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: The description has the keys and the types that Core Audio wants, and the
        // number is written before the call returns.
        done(unsafe {
            AudioHardwareCreateAggregateDevice(&device, NonNull::from(&mut tap.device))
        })?;
        Ok(tap)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "calls to Core Audio")]
        // SAFETY: They take numbers. 0 is one that was not made.
        let results = unsafe {
            [
                (self.device != 0).then(|| AudioHardwareDestroyAggregateDevice(self.device)),
                (self.source != 0).then(|| (self.functions.destroy)(self.source)),
            ]
        };
        for error in results.into_iter().flatten().filter_map(|s| done(s).err()) {
            tracing::debug!(%error, "a tap stays");
        }
    }
}

fn describe(without: &[AudioObjectID]) -> (Retained<CATapDescription>, String) {
    let without: Vec<_> = without.iter().map(|id| NSNumber::new_u32(*id)).collect();
    let without = NSArray::from_retained_slice(&without);
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: The class is there, or there would be no functions. The programs are numbers.
    unsafe {
        let description = CATapDescription::initStereoGlobalTapButExcludeProcesses(
            CATapDescription::alloc(),
            &without,
        );
        description.setName(&NSString::from_str("Veyvox"));
        description.setPrivate(true);
        // Everybody still hears it.
        description.setMuteBehavior(CATapMuteBehavior::Unmuted);
        let id = description.UUID().UUIDString().to_string();
        (description, id)
    }
}

/// Describes a device that has nothing but a tap: only devices can be listened to.
fn device_of(tap: &str) -> CFRetained<CFDictionary> {
    /// Two can be there at the same time, and none may have the id of another.
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let id = format!("{OWN}{}-{number}", std::process::id());

    let yes: &CFType = CFBoolean::new(true).as_ref();
    let tap = dictionary(&[
        (kAudioSubTapUIDKey, CFString::from_str(tap).as_ref()),
        // Its clock is the one of the device that plays, not of this one.
        (kAudioSubTapDriftCompensationKey, yes),
    ]);
    let taps = CFArray::from_objects(&[&*tap]);
    let device = dictionary(&[
        (
            kAudioAggregateDeviceNameKey,
            CFString::from_static_str("Veyvox").as_ref(),
        ),
        (
            kAudioAggregateDeviceUIDKey,
            CFString::from_str(&id).as_ref(),
        ),
        (kAudioAggregateDeviceTapListKey, (*taps).as_ref()),
        (kAudioAggregateDeviceTapAutoStartKey, yes),
        (kAudioAggregateDeviceIsPrivateKey, yes),
    ]);
    #[expect(unsafe_code, reason = "forgets the types of keys and values")]
    // SAFETY: It is the same dictionary, and nobody writes to it.
    unsafe {
        CFRetained::cast_unchecked(device)
    }
}

fn dictionary(entries: &[(&CStr, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let keys: Vec<_> = entries
        .iter()
        .map(|(key, _)| CFString::from_str(&key.to_string_lossy()))
        .collect();
    let keys: Vec<&CFString> = keys.iter().map(|key| &**key).collect();
    let values: Vec<&CFType> = entries.iter().map(|(_, value)| *value).collect();
    CFDictionary::from_slices(&keys, &values)
}
