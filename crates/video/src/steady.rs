//! How many bits an encoder may spend on each picture.

use std::collections::VecDeque;

/// With fewer pictures per second than this, one gets no larger: it would take too long to
/// send.
const FEWEST: u32 = 10;
/// How many pictures of bits may be missing before the encoder is asked for somewhat smaller ones.
const SOME_DEBT: i64 = 2;
/// The same before it is asked for much smaller ones.
const MUCH_DEBT: i64 = 6;
/// For how long the connection may have to send what was too much, in parts of a second. More
/// of it and a picture is left out.
const MOST_DEBT: i64 = 4;
/// What is missing beyond this is forgotten, in seconds. A connection that suddenly carries a
/// tenth, or a key frame that is far too large, would else stop a share for ten seconds.
const LONGEST_DEBT: i64 = 1;

/// What an encoder is told before each picture.
///
/// Encoders of graphics cards give each picture its share of a second as if there always were
/// as many as they were made for. A screen on which little happens has fewer, and all of them
/// would be bad although there is room. So a picture may also have what was not spent before it.
///
/// What is spent is counted here. Until 1.19 beta 6 this went by the rate that WebRTC told, which
/// counts over a second, and WebRTC left out pictures when there was too much. Each of them made
/// the rate lower, so the next picture got more, so that more had to be left out: a screen that
/// began to move came through with a few pictures a second.
#[derive(Debug)]
pub(crate) struct Allowance {
    /// Bits per second.
    bitrate: u32,
    /// Pictures per second.
    made_for: u32,
    /// When the last picture was captured, in milliseconds.
    last_ms: Option<i64>,
    /// Bits that may be spent, or are missing.
    left: i64,
    /// What those the encoder has were expected to take, in their order.
    expected: VecDeque<i64>,
    told: u32,
}

/// What happens with the next picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// It is encoded, after the encoder was told this bitrate if it is another one.
    Encode(Option<u32>),
    /// So much waits to be sent that it would only come later still.
    LeaveOut,
}

impl Allowance {
    /// For an encoder that was just made for this.
    pub(crate) fn new(bitrate: u32, made_for: u32) -> Self {
        let made_for = made_for.max(1);
        Self {
            bitrate,
            made_for,
            last_ms: None,
            left: i64::from(bitrate / made_for),
            expected: VecDeque::new(),
            told: bitrate,
        }
    }

    /// There are so many bits per second from now on.
    pub(crate) fn set(&mut self, bitrate: u32) {
        self.bitrate = bitrate;
        self.forget();
    }

    fn forget(&mut self) {
        self.left = self.left.max(-i64::from(self.bitrate) * LONGEST_DEBT);
    }

    /// Before the encoder gets a picture of this time. A key frame is never left out: somebody
    /// sees nothing without it.
    pub(crate) fn before(&mut self, at_ms: i64, is_key: bool) -> Next {
        let bitrate = i64::from(self.bitrate);
        let share = (bitrate / i64::from(self.made_for)).max(1);
        let most = i64::from((self.made_for / FEWEST).max(1));
        let since = self.last_ms.replace(at_ms).map_or(0, |last| at_ms - last);
        // After a second there is as much as there can be.
        let since = since.clamp(0, 1000);
        self.left = (self.left + bitrate * since / 1000).min(share * most);
        if self.left < -bitrate / MOST_DEBT && !is_key {
            return Next::LeaveOut;
        }

        // In whole pictures, so that an encoder that does well is left alone.
        let places = (since * i64::from(self.made_for) + 500) / 1000;
        let pictures = places.min(self.left / share).clamp(1, most);
        let told = if self.left < -share * MUCH_DEBT {
            bitrate / 2
        } else if self.left < -share * SOME_DEBT {
            bitrate * 3 / 4
        } else {
            bitrate * pictures
        };
        let expected = told / i64::from(self.made_for);
        self.left -= expected;
        self.expected.push_back(expected);
        let told = u32::try_from(told).unwrap_or(u32::MAX);
        let is_other = std::mem::replace(&mut self.told, told) != told;
        Next::Encode(is_other.then_some(told))
    }

    /// The encoder is done with the oldest picture it has, and made so many bytes of it.
    pub(crate) fn spent(&mut self, bytes: usize) {
        let expected = self.expected.pop_front().unwrap_or_default();
        let bits = i64::try_from(bytes).unwrap_or(i64::MAX).saturating_mul(8);
        self.left = self.left.saturating_add(expected).saturating_sub(bits);
        self.forget();
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const BITRATE: u32 = 4_800_000;
    /// A picture of 60 a second.
    const SHARE: usize = 10_000;

    /// An encoder that does as it is told, or not quite.
    struct Encoder {
        allowance: Allowance,
        told: u32,
        now: i64,
    }

    impl Encoder {
        fn new(made_for: u32) -> Self {
            Self {
                allowance: Allowance::new(BITRATE, made_for),
                told: BITRATE,
                now: 0,
            }
        }

        /// A picture after so long, and how many bytes the encoder was allowed. `None` if it did
        /// not get it.
        fn encode(&mut self, pause_ms: i64, times: f64) -> Option<usize> {
            self.now += pause_ms;
            let Next::Encode(told) = self.allowance.before(self.now, false) else {
                return None;
            };
            self.told = told.unwrap_or(self.told);
            let allowed = (self.told / self.allowance.made_for / 8) as usize;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_precision_loss,
                clippy::cast_sign_loss,
                reason = "the size of a picture"
            )]
            self.allowance.spent((allowed as f64 * times) as usize);
            Some(allowed)
        }
    }

    #[rstest]
    #[case::as_many(60, 17, 1)]
    #[case::half_as_many(60, 33, 2)]
    #[case::hardly_any(60, 1000, 6)]
    fn few_pictures_are_as_good_as_there_is_room(
        #[case] made_for: u32,
        #[case] pause_ms: i64,
        #[case] shares: usize,
    ) {
        let mut encoder = Encoder::new(made_for);
        let last = (0..20).filter_map(|_| encoder.encode(pause_ms, 1.0)).last();

        assert_eq!(last, Some(SHARE * shares));
    }

    #[test]
    fn one_that_is_made_for_few_gets_no_more() {
        let mut encoder = Encoder::new(5);
        encoder.encode(0, 1.0);

        assert_eq!(encoder.encode(1000, 1.0), Some(120_000));
    }

    #[test]
    fn a_screen_that_begins_to_move_has_one_large_picture() {
        let mut encoder = Encoder::new(60);
        encoder.encode(0, 1.0);

        assert_eq!(encoder.encode(1000, 1.0), Some(6 * SHARE));
        for _ in 0..30 {
            assert_eq!(encoder.encode(17, 1.0), Some(SHARE));
        }
    }

    #[test]
    fn more_pictures_than_agreed_are_smaller() {
        let mut encoder = Encoder::new(60);
        let sizes: Vec<_> = (0..200).map(|_| encoder.encode(11, 1.0)).collect();

        assert!(sizes.iter().all(Option::is_some), "{sizes:?}");
        assert!(sizes[100..].contains(&Some(SHARE / 2)), "{sizes:?}");
    }

    #[test]
    fn an_encoder_that_takes_too_much_gets_less_and_then_fewer_pictures() {
        let mut encoder = Encoder::new(60);
        let taken = (0..120).map(|_| encoder.encode(17, 3.0));
        let sizes: Vec<_> = taken.collect();

        let count = sizes.iter().flatten().count();
        assert!((60..110).contains(&count), "{count} of 120");
        let bytes: usize = sizes.iter().flatten().map(|allowed| allowed * 3).sum();
        // What there is in this time, and a quarter of a second that waits.
        let most = (BITRATE as usize / 8) * (120 * 17 + 300) / 1000;
        assert!(bytes < most, "{bytes} of {most}");
        // They are missing one at a time, and not in one piece.
        let longest = sizes.split(Option::is_some).map(<[_]>::len).max();
        assert!(longest <= Some(2), "{sizes:?}");
    }

    #[test]
    fn a_key_frame_is_never_left_out() {
        let mut allowance = Allowance::new(BITRATE, 60);
        allowance.before(0, true);
        allowance.spent(40 * SHARE);

        assert_eq!(allowance.before(17, false), Next::LeaveOut);
        assert!(matches!(allowance.before(33, true), Next::Encode(_)));
    }

    /// How long a picture that moves waits until one is encoded again.
    fn stands_still_ms(mut allowance: Allowance) -> i64 {
        let mut times = (1..).map(|count| count * 17);
        let next = times.find(|now| allowance.before(*now, false) != Next::LeaveOut);
        next.unwrap()
    }

    #[test]
    fn a_connection_that_suddenly_carries_little_does_not_stop_the_share() {
        let mut allowance = Allowance::new(BITRATE, 60);
        allowance.before(0, true);
        allowance.spent(15 * SHARE);
        allowance.set(BITRATE / 20);

        let ms = stands_still_ms(allowance);
        assert!(ms < 1000, "{ms}");
    }

    #[test]
    fn a_key_frame_that_is_far_too_large_does_not_stop_the_share() {
        let mut allowance = Allowance::new(BITRATE, 60);
        allowance.before(0, true);
        allowance.spent(500 * SHARE);

        let ms = stands_still_ms(allowance);
        assert!(ms < 1000, "{ms}");
    }

    #[test]
    fn another_bitrate_is_told_with_the_next_picture() {
        let mut encoder = Encoder::new(60);
        encoder.encode(0, 1.0);
        encoder.allowance.set(BITRATE / 2);

        assert_eq!(encoder.encode(17, 1.0), Some(SHARE / 2));
    }
}
