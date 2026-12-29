//! What macOS says when something does not work.

use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use objc2_av_foundation::AVError;
use objc2_foundation::NSError;
use objc2_screen_capture_kit::SCStreamErrorCode;

use crate::Problem;

/// How long the system may take for an answer. It asks the person again from time to time, even if
/// it was allowed.
const PATIENCE: Duration = Duration::from_secs(60);

/// What an error of `ScreenCaptureKit` or `AVFoundation` is. Their numbers are different.
pub(super) fn problem(error: &NSError) -> Problem {
    tracing::warn!(%error, "macOS does not capture");
    of_code(error.code())
}

fn of_code(code: isize) -> Problem {
    const DENIED: [isize; 2] = [
        SCStreamErrorCode::UserDeclined.0,
        AVError::ApplicationIsNotAuthorizedToUseDevice.0,
    ];
    // The system has a button of its own that ends a capture.
    const MISSING: [isize; 5] = [
        SCStreamErrorCode::NoCaptureSource.0,
        SCStreamErrorCode::UserStopped.0,
        SCStreamErrorCode::SystemStoppedStream.0,
        AVError::DeviceWasDisconnected.0,
        AVError::DeviceNotConnected.0,
    ];
    const BUSY: [isize; 2] = [
        AVError::DeviceAlreadyUsedByAnotherSession.0,
        AVError::DeviceInUseByAnotherApplication.0,
    ];
    match code {
        code if DENIED.contains(&code) => Problem::Denied,
        code if MISSING.contains(&code) => Problem::Missing,
        code if BUSY.contains(&code) => Problem::Busy,
        _ => Problem::Failed,
    }
}

/// Waits for what the system says on a thread of its own.
pub(super) fn answer<T>(answers: &Receiver<T>) -> Result<T, Problem> {
    answer_until(answers, Instant::now() + PATIENCE).ok_or_else(|| {
        tracing::warn!("macOS does not answer");
        Problem::Failed
    })
}

/// The same, but not longer than this.
pub(super) fn answer_until<T>(answers: &Receiver<T>, until: Instant) -> Option<T> {
    let left = until.saturating_duration_since(Instant::now());
    answers.recv_timeout(left).ok()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::the_person_says_no(-3801, Problem::Denied)]
    #[case::the_person_ends_it(-3817, Problem::Missing)]
    #[case::unplugged(-11808, Problem::Missing)]
    #[case::taken(-11815, Problem::Busy)]
    #[case::anything_else(-3811, Problem::Failed)]
    fn an_error_is_what_the_app_can_say(#[case] code: isize, #[case] expected: Problem) {
        assert_eq!(of_code(code), expected);
    }
}
