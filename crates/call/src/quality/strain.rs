//! Whether a share is too much for this computer or its upload.

use veyvox_protocol::admin::StreamingLimits;

use super::{
    governor::Strain,
    screen::{ENOUGH, ScreenChoice, Step, step_kbps, steps},
};
use crate::engine::Codec;

/// A picture may take longer to encode than the next one takes to come: video chips work on
/// more than one at a time.
const SLOW: f64 = 1.5;
/// Beside a game less: a video chip that takes this long shares a card that is full.
const SLOW_BESIDE_GAME: f64 = 0.75;
/// The pictures take about all that the upload carries. A screen that stands still does not
/// say how much that is.
const FILLED: f64 = 0.7;
/// How many of the pictures have to come through. WebRTC leaves some out when an encoder or the
/// upload cannot keep up, and says nothing of it.
const MOST_COME: f64 = 0.7;
/// With fewer than this it is a slide show.
const HARDLY_ANY_COME: f64 = 0.4;
/// A picture that takes as long as so many is far too late.
const FAR_TOO_SLOW: f64 = 3.0;

/// What was measured of a share since the last look at it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Load {
    /// The encoder itself says that it has no time.
    pub is_slow: bool,
    /// How long a picture took to encode.
    pub encode_ms: Option<f64>,
    /// What the upload is believed to carry.
    pub upload_kbps: Option<u32>,
    /// What all pictures took of it.
    pub sent_kbps: Option<u32>,
    /// How many of the pictures there were came through the encoder, 1 is all. `None` while
    /// there are hardly any.
    pub shown: Option<f64>,
    /// Whether a game runs on this computer.
    pub is_beside_game: bool,
}

/// What that means for a share that is `step` steps below the first.
#[must_use]
pub fn strain(
    load: Load,
    choice: ScreenChoice,
    limits: &StreamingLimits,
    codec: Codec,
    step: usize,
) -> Strain {
    let steps = steps(choice, limits, codec);
    let step = step.min(steps.len() - 1);
    let needs = |step: &Step| ENOUGH * f64::from(step_kbps(step, limits, codec));

    let pause_ms = 1000.0 / f64::from(steps[step].framerate().max(1));
    let most = if load.is_beside_game {
        SLOW_BESIDE_GAME
    } else {
        SLOW
    };
    let takes = |pauses: f64| load.encode_ms.is_some_and(|ms| ms > pause_ms * pauses);
    let shows_less = |than: f64| load.shown.is_some_and(|shown| shown < than);
    let is_slow = load.is_slow || takes(most) || shows_less(MOST_COME);

    // Who chose a size keeps it: there WebRTC decides what gives way to the network.
    let upload = load.upload_kbps.filter(|_| choice.is_size_automatic());
    let upload = upload.map(f64::from);
    let is_filled = |upload: f64| {
        let sent = load.sent_kbps.map_or(0.0, f64::from);
        sent >= upload * FILLED
    };
    let is_narrow = upload.is_some_and(|it| it < needs(&steps[step]) && is_filled(it));
    let above = step.checked_sub(1).map(|above| needs(&steps[above]));
    Strain {
        is_short: is_slow || is_narrow,
        is_bad: takes(FAR_TOO_SLOW) || shows_less(HARDLY_ANY_COME),
        may_rise: upload
            .zip(above)
            .is_none_or(|(upload, above)| upload >= above),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_protocol::admin::Resolution;

    use super::{super::default_limits, *};

    fn of(load: Load, choice: ScreenChoice, step: usize) -> Strain {
        strain(load, choice, &default_limits(), Codec::H265, step)
    }

    fn encoding(ms: f64, is_beside_game: bool) -> Load {
        Load {
            encode_ms: Some(ms),
            is_beside_game,
            ..Load::default()
        }
    }

    fn sending(upload_kbps: u32, sent_kbps: u32) -> Load {
        Load {
            upload_kbps: Some(upload_kbps),
            sent_kbps: Some(sent_kbps),
            ..Load::default()
        }
    }

    #[rstest]
    #[case::as_usual(encoding(6.0, false), false)]
    #[case::two_at_a_time(encoding(20.0, false), false)]
    #[case::too_long(encoding(26.0, false), true)]
    #[case::as_usual_beside_a_game(encoding(9.0, true), false)]
    #[case::too_long_beside_a_game(encoding(13.0, true), true)]
    fn a_picture_has_so_long_to_be_encoded(#[case] load: Load, #[case] is_short: bool) {
        assert_eq!(
            of(load, ScreenChoice::default(), 0).is_short,
            is_short,
            "{load:?}"
        );
    }

    #[rstest]
    #[case::nobody_knows(None, false, false)]
    #[case::nearly_all(Some(0.9), false, false)]
    #[case::half(Some(0.5), true, false)]
    #[case::a_slide_show(Some(0.1), true, true)]
    fn pictures_that_are_left_out_count(
        #[case] shown: Option<f64>,
        #[case] is_short: bool,
        #[case] is_bad: bool,
    ) {
        let load = Load {
            shown,
            ..Load::default()
        };
        let strain = of(load, ScreenChoice::default(), 0);

        assert_eq!((strain.is_short, strain.is_bad), (is_short, is_bad));
    }

    #[test]
    fn an_encoder_that_is_far_too_slow_is_worse_than_a_slow_one() {
        let is_bad = |ms| of(encoding(ms, false), ScreenChoice::default(), 0).is_bad;

        assert!(!is_bad(40.0));
        assert!(is_bad(60.0));
    }

    #[test]
    fn fewer_pictures_have_more_time() {
        // The third step is the first with half as many.
        assert!(of(encoding(13.0, true), ScreenChoice::default(), 1).is_short);
        assert!(!of(encoding(13.0, true), ScreenChoice::default(), 2).is_short);
    }

    #[rstest]
    #[case::enough(sending(5_000, 5_000), false)]
    #[case::too_little(sending(4_000, 3_800), true)]
    #[case::nobody_knows_yet(sending(900, 100), false)]
    fn a_narrow_upload_gets_smaller_pictures(#[case] load: Load, #[case] is_short: bool) {
        assert_eq!(of(load, ScreenChoice::default(), 0).is_short, is_short);
    }

    #[test]
    fn a_larger_picture_waits_for_the_upload() {
        let choice = ScreenChoice::default();

        assert!(!of(sending(3_000, 2_900), choice, 1).is_short);
        assert!(!of(sending(3_000, 2_900), choice, 1).may_rise);
        assert!(of(sending(5_500, 3_900), choice, 1).may_rise);
    }

    #[test]
    fn a_chosen_size_is_left_to_the_network() {
        let chosen = ScreenChoice {
            height: Some(Resolution::Lines(1080)),
            ..ScreenChoice::default()
        };

        let strain = of(sending(1_000, 1_000), chosen, 1);
        assert!(!strain.is_short && strain.may_rise);
    }
}
