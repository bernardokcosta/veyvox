//! What Core Audio knows about its objects: devices, streams, programs.

use std::{ffi::c_void, ptr::NonNull};

use block2::RcBlock;
use objc2_core_audio::{
    AudioObjectAddPropertyListenerBlock, AudioObjectGetPropertyData,
    AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertyScope, AudioObjectPropertySelector, AudioObjectRemovePropertyListenerBlock,
    AudioObjectSetPropertyData, kAudioHardwareBadObjectError, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
};
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::{CFRetained, CFString};

/// The object that knows all others.
pub(super) const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
pub(super) const GLOBAL: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal;

/// Core Audio says no, with its number for the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Core Audio error {0:#x}")]
pub(super) struct Refused(pub(super) i32);

pub(super) fn done(status: i32) -> Result<(), Refused> {
    if status == 0 {
        Ok(())
    } else {
        Err(Refused(status))
    }
}

/// A value that Core Audio can write.
///
/// # Safety
///
/// Every pattern of bits has to be a value.
#[expect(unsafe_code, reason = "says something about memory")]
pub(super) unsafe trait Plain: Copy {
    const ZERO: Self;
}

#[expect(unsafe_code, reason = "says something about memory")]
// SAFETY: It is a number.
unsafe impl Plain for u32 {
    const ZERO: Self = 0;
}

#[expect(unsafe_code, reason = "says something about memory")]
// SAFETY: It is a number.
unsafe impl Plain for f64 {
    const ZERO: Self = 0.0;
}

#[expect(unsafe_code, reason = "says something about memory")]
// SAFETY: They are numbers.
unsafe impl Plain for [u32; 2] {
    const ZERO: Self = [0; 2];
}

#[expect(unsafe_code, reason = "says something about memory")]
// SAFETY: It is made of numbers.
unsafe impl Plain for AudioStreamBasicDescription {
    const ZERO: Self = Self {
        mSampleRate: 0.0,
        mFormatID: 0,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: 0,
        mBytesPerFrame: 0,
        mChannelsPerFrame: 0,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
}

/// A property of an object that has one value.
pub(super) fn one<T: Plain>(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Result<T, Refused> {
    let mut value = [T::ZERO];
    let count = read(object, selector, scope, &mut value)?;
    if count == 1 {
        Ok(value[0])
    } else {
        Err(Refused(kAudioHardwareBadObjectError))
    }
}

/// A property of an object that is a list of others.
pub(super) fn list(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Result<Vec<AudioObjectID>, Refused> {
    let mut size = 0;
    #[expect(unsafe_code, reason = "a call to Core Audio")]
    // SAFETY: Both live longer than the call.
    done(unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&address(selector, scope)),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    })?;

    let mut all = vec![0; size as usize / size_of::<AudioObjectID>()];
    // There can be fewer now, and what is new comes with a sign.
    let count = read(object, selector, scope, &mut all)?;
    all.truncate(count);
    Ok(all)
}

/// Fills values, and gives how many of them were written.
fn read<T: Plain>(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
    values: &mut [T],
) -> Result<usize, Refused> {
    let Some(first) = NonNull::new(values.as_mut_ptr()).filter(|_| !values.is_empty()) else {
        return Ok(0);
    };
    let mut size = u32::try_from(size_of_val(values)).unwrap_or(0);
    #[expect(unsafe_code, reason = "a call to Core Audio")]
    // SAFETY: It writes at most as many bytes as it is told there are, and any bytes are a
    // value.
    done(unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address(selector, scope)),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            first.cast(),
        )
    })?;
    Ok(size as usize / size_of::<T>())
}

/// A property of an object that is text.
pub(super) fn text(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
) -> Result<String, Refused> {
    let mut text: *mut CFString = std::ptr::null_mut();
    #[expect(clippy::cast_possible_truncation, reason = "a pointer is small")]
    let mut size = size_of_val(&text) as u32;
    #[expect(unsafe_code, reason = "a call to Core Audio")]
    // SAFETY: The selectors this is used with give a string, whose pointer fits.
    done(unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address(selector, GLOBAL)),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut text).cast(),
        )
    })?;

    let text = NonNull::new(text).ok_or(Refused(kAudioHardwareBadObjectError))?;
    #[expect(unsafe_code, reason = "Core Audio gives a pointer")]
    // SAFETY: Whoever asks for the text gets it with the duty to release it.
    let text = unsafe { CFRetained::from_raw(text) };
    Ok(text.to_string())
}

/// Sets a property that is more than a number.
///
/// # Safety
///
/// The bytes have to be what the property is made of.
#[expect(unsafe_code, reason = "nothing here knows what a property is made of")]
pub(super) unsafe fn set(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
    data: NonNull<c_void>,
    size: u32,
) -> Result<(), Refused> {
    // SAFETY: The caller says so, and the address lives longer than the call.
    done(unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&address(selector, scope)),
            0,
            std::ptr::null(),
            size,
            data,
        )
    })
}

const fn address(
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

type Block = RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>;

/// Calls something each time a property changes, until it is dropped.
pub(super) struct Listener {
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    block: Block,
}

impl Listener {
    pub(super) fn new(
        object: AudioObjectID,
        selector: AudioObjectPropertySelector,
        scope: AudioObjectPropertyScope,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Refused> {
        let listener = Self {
            object,
            address: address(selector, scope),
            block: RcBlock::new(move |_, _| changed()),
        };
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: The block can be called on any thread, and Core Audio holds it as long as it
        // may call it.
        done(unsafe {
            AudioObjectAddPropertyListenerBlock(
                object,
                NonNull::from(&listener.address),
                None,
                RcBlock::as_ptr(&listener.block),
            )
        })?;
        Ok(listener)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Core Audio")]
        // SAFETY: It is what was given when this was made.
        let result = done(unsafe {
            AudioObjectRemovePropertyListenerBlock(
                self.object,
                NonNull::from(&self.address),
                None,
                RcBlock::as_ptr(&self.block),
            )
        });
        if let Err(error) = result {
            // One that was unplugged is not there any more.
            tracing::debug!(%error, "changes of a device are still told");
        }
    }
}
