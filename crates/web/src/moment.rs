//! Where a film is, from what an element of the page says about itself.

use veyvox_call::player::{FilmMoment, FilmState};

/// From here on (`HAVE_FUTURE_DATA`) an element has something to go on with.
const CAN_GO_ON: u16 = 3;

/// What an element says about itself. Times are in seconds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Element {
    pub(crate) is_paused: bool,
    pub(crate) is_over: bool,
    /// Its `readyState`.
    pub(crate) readiness: u16,
    pub(crate) at: f64,
    /// The parts that have arrived.
    pub(crate) loaded: Vec<(f64, f64)>,
}

pub(crate) fn moment(element: &Element) -> FilmMoment {
    let state = if element.is_over {
        FilmState::Over
    } else if element.is_paused {
        FilmState::Paused
    } else if element.readiness < CAN_GO_ON {
        FilmState::Waiting
    } else {
        FilmState::Playing
    };
    let here = |(from, to): &&(f64, f64)| (*from..=*to).contains(&element.at);
    let loaded = element.loaded.iter().find(here);
    FilmMoment {
        state,
        at_ms: millis(element.at).unwrap_or_default(),
        loaded_ms: loaded.and_then(|(_, to)| millis(*to)).unwrap_or_default(),
    }
}

/// `None` for what has no end, or none that is known.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is neither below nothing nor endless"
)]
pub(crate) fn millis(seconds: f64) -> Option<u64> {
    (seconds.is_finite() && seconds >= 0.0).then(|| (seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(true, false, 4, FilmState::Paused)]
    #[case(true, true, 4, FilmState::Over)]
    #[case(false, false, 2, FilmState::Waiting)]
    #[case(false, false, 3, FilmState::Playing)]
    fn an_element_says_what_a_film_does(
        #[case] is_paused: bool,
        #[case] is_over: bool,
        #[case] readiness: u16,
        #[case] expected: FilmState,
    ) {
        let element = Element {
            is_paused,
            is_over,
            readiness,
            at: 0.0,
            loaded: Vec::new(),
        };
        assert_eq!(moment(&element).state, expected);
    }

    #[test]
    fn only_what_goes_on_from_here_counts_as_loaded() {
        let element = Element {
            is_paused: false,
            is_over: false,
            readiness: 4,
            at: 12.5,
            loaded: vec![(0.0, 4.0), (10.0, 20.25), (30.0, 40.0)],
        };

        let moment = moment(&element);

        assert_eq!((moment.at_ms, moment.loaded_ms), (12_500, 20_250));
    }

    #[test]
    fn what_has_no_end_has_no_length() {
        assert_eq!(millis(f64::INFINITY), None);
        assert_eq!(millis(f64::NAN), None);
        assert_eq!(millis(1.2345), Some(1_235));
    }
}
