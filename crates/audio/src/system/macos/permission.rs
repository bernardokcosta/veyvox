//! Whether this program may hear.

use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};

/// What the person said about the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Permission {
    Given,
    Refused,
    /// Nothing yet. Opening it asks, and until there is an answer it hears silence.
    Open,
}

pub(super) fn microphone() -> Permission {
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: The constant is one of the two the method takes.
    let status = unsafe {
        AVMediaTypeAudio.map(|audio| AVCaptureDevice::authorizationStatusForMediaType(audio))
    };
    match status {
        Some(AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted) => {
            Permission::Refused
        }
        Some(AVAuthorizationStatus::NotDetermined) => Permission::Open,
        _ => Permission::Given,
    }
}
