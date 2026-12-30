//! How much an encoder is asked for when there are few pictures.

/// With fewer pictures per second than this, one gets no larger: it would take too long to
/// send.
const FEWEST: f64 = 10.0;

/// Encoders of graphics cards give each picture its share of a second as if there always were
/// as many as they were made for. A screen on which little happens has fewer, and all of them
/// would be bad although there is room.
pub(crate) fn for_steady_pictures(bitrate: u32, rate: f64, made_for: u32) -> u32 {
    let most = f64::from(made_for);
    let share = most / rate.clamp(FEWEST.min(most), most);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is positive, and too much becomes the most there is"
    )]
    let bitrate = (f64::from(bitrate) * share) as u32;
    bitrate
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::as_many(60.0, 4_000_000)]
    #[case::half_as_many(30.0, 8_000_000)]
    #[case::hardly_any(1.0, 24_000_000)]
    #[case::more_than_agreed(90.0, 4_000_000)]
    fn few_pictures_are_as_good_as_there_is_room(#[case] rate: f64, #[case] asked: u32) {
        assert_eq!(for_steady_pictures(4_000_000, rate, 60), asked);
    }

    #[test]
    fn an_encoder_for_few_pictures_is_asked_for_what_there_is() {
        assert_eq!(for_steady_pictures(1_000_000, 2.0, 5), 1_000_000);
    }
}
