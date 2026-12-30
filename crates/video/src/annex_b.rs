//! What is in H.264 as it goes over the network: parts, each after a start code.

/// A part that says how the pictures of a sequence are made.
const SEQUENCE: u8 = 7;
/// A part that only says that a picture begins.
#[cfg(windows)]
const BEGIN: u8 = 9;
const KIND: u8 = 0x1f;
const START: [u8; 3] = [0, 0, 1];

/// Whether pictures can be decoded from here on without anything that came before.
pub(crate) fn has_sequence(bytes: &[u8]) -> bool {
    bytes
        .windows(START.len() + 1)
        .any(|part| part[..START.len()] == START && part[START.len()] & KIND == SEQUENCE)
}

/// What a decoder reads after a picture to know at once that it was complete: that the next
/// one begins, which can be of any kind.
#[cfg(windows)]
pub(crate) const END: [u8; 6] = [0, 0, 0, 1, BEGIN, 0xf0];

/// Leaves out that a picture begins, for one that comes after [`END`].
#[cfg(windows)]
pub(crate) fn without_begin(bytes: &[u8]) -> &[u8] {
    let parts = || bytes.windows(START.len() + 1).enumerate();
    let is_part = |part: &[u8]| part[..START.len()] == START;
    let mut found = parts().filter(|(_, part)| is_part(part));
    match (found.next(), found.next()) {
        (Some((_, first)), Some((second, _))) if first[START.len()] & KIND == BEGIN => {
            &bytes[second..]
        }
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
        assert_eq!(has_sequence(bytes), is_there);
    }

    #[cfg(windows)]
    #[rstest]
    #[case::with_one(&[0, 0, 0, 1, 9, 0x30, 0, 0, 0, 1, 0x41, 7], &[0, 0, 1, 0x41, 7])]
    #[case::without(&[0, 0, 1, 0x67, 7, 0, 0, 1, 0x68], &[0, 0, 1, 0x67, 7, 0, 0, 1, 0x68])]
    #[case::nothing_else(&[0, 0, 1, 9, 0xf0], &[0, 0, 1, 9, 0xf0])]
    fn a_begin_is_left_out(#[case] bytes: &[u8], #[case] left: &[u8]) {
        assert_eq!(without_begin(bytes), left);
    }
}
