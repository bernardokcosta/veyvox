//! Whether this program may see.

use std::sync::mpsc::channel;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeVideo};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

use crate::Problem;

/// Asks for the screen if nobody did before. The answer counts only for the next start of the
/// program, so there is nothing to wait for.
pub(super) fn screen() -> Result<(), Problem> {
    if CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() {
        Ok(())
    } else {
        Err(Problem::Denied)
    }
}

/// The word of `AVFoundation` for cameras.
pub(super) fn video() -> Result<&'static AVMediaType, Problem> {
    #[expect(unsafe_code, reason = "a constant of macOS")]
    // SAFETY: AVFoundation has it since there are cameras.
    let video = unsafe { AVMediaTypeVideo };
    video.ok_or(Problem::Failed)
}

/// Asks for the camera if nobody did before, and waits for what the person says.
pub(super) fn camera() -> Result<(), Problem> {
    let video = video()?;
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: the constant is one of the two the method takes.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) };
    let is_given = match status {
        AVAuthorizationStatus::Authorized => true,
        AVAuthorizationStatus::NotDetermined => is_given_now(video),
        _ => false,
    };
    is_given.then_some(()).ok_or(Problem::Denied)
}

fn is_given_now(video: &AVMediaType) -> bool {
    let (tell, answers) = channel();
    let handler = RcBlock::new(move |is_given: Bool| {
        let _ = tell.send(is_given.as_bool());
    });
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: as above. The block is kept by the system, and may run on any thread: all it has
    // is a sender.
    unsafe {
        AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &handler);
    }
    // Only the system may have the sender: if it forgets the question, that is an answer.
    drop(handler);
    answers.recv().unwrap_or(false)
}
