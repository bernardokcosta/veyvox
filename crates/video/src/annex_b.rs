//! What is in H.264 and H.265 as they go over the network: parts, each after a start code.

use crate::Profile;

const START: [u8; 3] = [0, 0, 1];

/// What the first byte of a part says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// How the pictures of a sequence are made.
    Sequence,
    /// Only that a picture begins.
    Begin,
    Other,
}

const fn kind(profile: Profile, first: u8) -> Kind {
    let (number, sequence, begin) = match profile {
        Profile::Hevc => ((first >> 1) & 0x3f, 33, 35),
        Profile::High | Profile::ConstrainedBaseline => (first & 0x1f, 7, 9),
    };
    if number == sequence {
        Kind::Sequence
    } else if number == begin {
        Kind::Begin
    } else {
        Kind::Other
    }
}

/// Where the parts begin, and what they are.
fn parts(profile: Profile, bytes: &[u8]) -> impl Iterator<Item = (usize, Kind)> {
    let places = bytes.windows(START.len() + 1).enumerate();
    places
        .filter(|(_, part)| part[..START.len()] == START)
        .map(move |(place, part)| (place, kind(profile, part[START.len()])))
}

/// Whether pictures can be decoded from here on without anything that came before.
pub(crate) fn has_sequence(profile: Profile, bytes: &[u8]) -> bool {
    parts(profile, bytes).any(|(_, kind)| kind == Kind::Sequence)
}

/// What a decoder reads after a picture to know at once that it was complete: that the next
/// one begins, which can be of any kind.
#[cfg(windows)]
pub(crate) const fn end(profile: Profile) -> &'static [u8] {
    match profile {
        Profile::Hevc => &[0, 0, 0, 1, 0x46, 1, 0x50],
        Profile::High | Profile::ConstrainedBaseline => &[0, 0, 0, 1, 9, 0xf0],
    }
}

/// Leaves out that a picture begins, for one that comes after [`end`].
#[cfg(windows)]
pub(crate) fn without_begin(profile: Profile, bytes: &[u8]) -> &[u8] {
    let mut found = parts(profile, bytes);
    match (found.next(), found.next()) {
        (Some((_, Kind::Begin)), Some((second, _))) => &bytes[second..],
        _ => bytes,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::at_the_start(&[0, 0, 0, 1, 0x67, 0x64], true)]
    #[case::after_something_else(&[0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x27], true)]
    #[case::only_a_picture(&[0, 0, 0, 1, 0x65, 0x67], false)]
    #[case::cut_off(&[0, 0, 1], false)]
    #[case::nothing(&[], false)]
    fn a_sequence_is_found(#[case] bytes: &[u8], #[case] is_there: bool) {
        assert_eq!(has_sequence(Profile::High, bytes), is_there);
    }

    #[rstest]
    #[case::after_what_all_layers_share(&[0, 0, 0, 1, 0x40, 1, 0, 0, 0, 1, 0x42, 1], true)]
    #[case::only_a_picture(&[0, 0, 0, 1, 0x26, 1, 0x42], false)]
    #[case::of_the_older_codec(&[0, 0, 0, 1, 0x67, 0x64], false)]
    fn a_sequence_of_h265_is_found(#[case] bytes: &[u8], #[case] is_there: bool) {
        assert_eq!(has_sequence(Profile::Hevc, bytes), is_there);
    }

    #[cfg(windows)]
    #[rstest]
    #[case::with_one(&[0, 0, 0, 1, 9, 0x30, 0, 0, 0, 1, 0x41, 7], &[0, 0, 1, 0x41, 7])]
    #[case::without(&[0, 0, 1, 0x67, 7, 0, 0, 1, 0x68], &[0, 0, 1, 0x67, 7, 0, 0, 1, 0x68])]
    #[case::nothing_else(&[0, 0, 1, 9, 0xf0], &[0, 0, 1, 9, 0xf0])]
    fn a_begin_is_left_out(#[case] bytes: &[u8], #[case] left: &[u8]) {
        assert_eq!(without_begin(Profile::High, bytes), left);
    }

    #[cfg(windows)]
    #[test]
    fn a_begin_of_h265_is_left_out() {
        let bytes = [0, 0, 0, 1, 0x46, 1, 0x50, 0, 0, 0, 1, 0x02, 1];

        assert_eq!(without_begin(Profile::Hevc, &bytes), [0, 0, 1, 0x02, 1]);
        assert_eq!(without_begin(Profile::High, &bytes), bytes);
    }
}
