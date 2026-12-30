//! What a call says to the person, in their words.

use veyvox_call::{engine::Problem, session::Notice};

use crate::parts::Tone;

/// How to say it: the key of the text and how serious it is.
pub(super) const fn words(notice: Notice) -> (&'static str, Tone) {
    match notice {
        Notice::JoinedElsewhere => ("voice:feedback.joinedOtherSession", Tone::Info),
        Notice::NoMicrophone(Problem::Missing) => ("voice:micPrearm.notFound", Tone::Info),
        Notice::NoMicrophone(Problem::Denied) => ("voice:micPrearm.denied", Tone::Warning),
        Notice::NoMicrophone(_) => ("voice:micRetry.failed", Tone::Warning),
        Notice::MicrophoneLost(Problem::Denied) => {
            ("voice:feedback.micPermissionRevoked", Tone::Warning)
        }
        Notice::MicrophoneLost(_) => ("voice:feedback.micDisconnected", Tone::Warning),
        Notice::OtherMicrophone => ("voice:feedback.micDisconnectedDefault", Tone::Warning),
        Notice::NoCamera(Problem::Denied) => ("voice:joinSheet.cameraDenied", Tone::Warning),
        Notice::NoCamera(Problem::Missing) => {
            ("voice:joinSheet.previewError.notFound", Tone::Warning)
        }
        Notice::NoCamera(Problem::Busy) => ("voice:joinSheet.previewError.inUse", Tone::Warning),
        Notice::NoCamera(Problem::Cancelled | Problem::Failed)
        | Notice::CameraLost(Problem::Cancelled | Problem::Busy | Problem::Failed) => {
            ("voice:feedback.cameraUnavailable", Tone::Warning)
        }
        Notice::CameraLost(Problem::Denied) => {
            ("voice:feedback.cameraPermissionRevoked", Tone::Warning)
        }
        Notice::CameraLost(Problem::Missing) => {
            ("voice:feedback.cameraDisconnected", Tone::Warning)
        }
        Notice::CameraNotSwitched => ("voice:feedback.cameraSwitchFailed", Tone::Warning),
        Notice::NoScreen(_) => ("voice:screenPicker.captureFailed", Tone::Warning),
        Notice::NoSound => ("voice:streamSettings.systemAudioAddFailed", Tone::Warning),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_locale::{Catalog, Language};

    use super::*;

    #[rstest]
    #[case(Notice::JoinedElsewhere)]
    #[case(Notice::NoMicrophone(Problem::Denied))]
    #[case(Notice::NoMicrophone(Problem::Missing))]
    #[case(Notice::NoMicrophone(Problem::Failed))]
    #[case(Notice::MicrophoneLost(Problem::Denied))]
    #[case(Notice::MicrophoneLost(Problem::Missing))]
    #[case(Notice::OtherMicrophone)]
    #[case(Notice::NoCamera(Problem::Denied))]
    #[case(Notice::NoCamera(Problem::Missing))]
    #[case(Notice::NoCamera(Problem::Busy))]
    #[case(Notice::NoCamera(Problem::Failed))]
    #[case(Notice::CameraLost(Problem::Denied))]
    #[case(Notice::CameraLost(Problem::Missing))]
    #[case(Notice::CameraNotSwitched)]
    #[case(Notice::NoScreen(Problem::Failed))]
    #[case(Notice::NoSound)]
    fn every_notice_has_words(#[case] notice: Notice) {
        let (key, _) = words(notice);

        assert_ne!(Catalog::load(Language::En).get(key), key);
    }
}
