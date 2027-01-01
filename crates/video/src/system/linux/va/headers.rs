//! What a decoder has to know before the first picture, and before each one.
//!
//! Some drivers write this themselves and leave out what the colours mean, others want it
//! from the program.

use super::bits::{Reader, Writer, escape, unescape};
use crate::{EncoderSetup, Profile, Size};

/// How many bits the number of a picture has, and the number that says its order.
pub(super) const FRAME_BITS: u32 = 16;
pub(super) const ORDER_BITS: u32 = 16;
/// How many pictures another one can be made of.
pub(super) const REFERENCES: u32 = 1;
/// How coarse a picture is where nothing else is said.
pub(super) const QUANTIZER: u8 = 26;

/// Parts of the stream, and how much others need them.
const SEQUENCE: u8 = 0x67;
const PICTURE: u8 = 0x68;
const KEY: u8 = 0x65;
const OTHER: u8 = 0x61;
const KIND: u8 = 0x1f;
const START: [u8; 4] = [0, 0, 0, 1];

const BASELINE: u8 = 66;
const HIGH: u8 = 100;
/// Decoders of the simpler profiles can read it as well.
const CONSTRAINED: u8 = 0xe0;

/// High definition: how the numbers of colours are to be read.
const BT709: u32 = 1;
/// The kind of picture it was is not known.
const NO_KIND: u32 = 5;

/// How much a decoder has to be able to do: blocks per second, blocks of a picture and
/// thousands of bits per second.
const LEVELS: [(u8, u32, u32, u32); 9] = [
    (30, 40_500, 1620, 10_000),
    (31, 108_000, 3600, 14_000),
    (32, 216_000, 5120, 20_000),
    (40, 245_760, 8192, 20_000),
    (42, 522_240, 8704, 50_000),
    (50, 589_824, 22_080, 135_000),
    (51, 983_040, 36_864, 240_000),
    (52, 2_073_600, 36_864, 240_000),
    (62, 16_711_680, 139_264, 800_000),
];

/// The sides of a block.
const BLOCK: u32 = 16;

/// A size in whole blocks.
pub(super) const fn blocks(size: Size) -> Size {
    Size::new(size.width.div_ceil(BLOCK), size.height.div_ceil(BLOCK))
}

/// A size that is whole blocks, which is how large pictures are inside of an encoder.
pub(super) const fn whole(size: Size) -> Size {
    let blocks = blocks(size);
    Size::new(blocks.width * BLOCK, blocks.height * BLOCK)
}

/// The least that a decoder has to be able to do.
pub(super) fn level(setup: &EncoderSetup) -> u8 {
    let blocks = blocks(setup.size);
    let count = blocks.width * blocks.height;
    let fits = |&&(_, speed, picture, bitrate): &&(u8, u32, u32, u32)| {
        count <= picture
            && count.saturating_mul(setup.rate) <= speed
            && setup.bitrate / 1000 <= bitrate
    };
    let level = LEVELS.iter().find(fits).or(LEVELS.last());
    level.map_or(0, |level| level.0)
}

/// What is common to all pictures, with a start code.
pub(super) fn sequence(setup: &EncoderSetup) -> Vec<u8> {
    let mut to = Writer::default();
    let (profile, limits) = match setup.profile {
        Profile::ConstrainedBaseline => (BASELINE, CONSTRAINED),
        Profile::High | Profile::Hevc => (HIGH, 0),
    };
    for byte in [profile, limits, level(setup)] {
        to.bits(byte.into(), 8);
    }
    to.number(0);
    if setup.profile == Profile::High {
        // Half as much colour each way, eight bits for each number, nothing special.
        to.number(1);
        to.number(0);
        to.number(0);
        to.bits(0, 2);
    }
    to.number(FRAME_BITS - 4);
    to.number(0);
    to.number(ORDER_BITS - 4);
    to.number(REFERENCES);
    to.bit(false);
    let blocks = blocks(setup.size);
    to.number(blocks.width - 1);
    to.number(blocks.height - 1);
    // Whole pictures, not every other line.
    to.bit(true);
    to.bit(true);

    let whole = whole(setup.size);
    let is_cropped = whole != setup.size;
    to.bit(is_cropped);
    if is_cropped {
        to.number(0);
        to.number((whole.width - setup.size.width) / 2);
        to.number(0);
        to.number((whole.height - setup.size.height) / 2);
    }
    describe(&mut to, REFERENCES);
    part(SEQUENCE, to)
}

/// Says what the colours mean, and that no picture waits for a later one.
fn describe(to: &mut Writer, references: u32) {
    to.bit(true);
    // Nothing about the shape of pixels, and nothing about edges.
    to.bits(0, 2);
    to.bit(true);
    to.bits(NO_KIND, 3);
    // Black is not 0.
    to.bit(false);
    to.bit(true);
    for _ in 0..3 {
        to.bits(BT709, 8);
    }
    // Nothing about where the colour is, about time, or about how full a decoder gets.
    to.bits(0, 5);
    to.bit(true);
    to.bit(true);
    for limit in [0, 0, 15, 15, 0, references] {
        to.number(limit);
    }
}

/// What is common to all pictures until it is said anew, with a start code.
pub(super) fn picture(profile: Profile) -> Vec<u8> {
    let is_high = profile == Profile::High;
    let mut to = Writer::default();
    to.number(0);
    to.number(0);
    to.bit(is_high);
    to.bit(false);
    // One slice group, one picture to look at each way, and none counts more than others.
    for _ in 0..3 {
        to.number(0);
    }
    to.bits(0, 3);
    // The quantizer that everything begins with, twice, and none of its own for colour.
    for _ in 0..3 {
        to.number(0);
    }
    to.bit(true);
    to.bits(0, 2);
    if is_high {
        to.bit(true);
        to.bit(false);
        to.number(0);
    }
    part(PICTURE, to)
}

/// Which picture it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame {
    pub(super) is_key: bool,
    /// Counted from the last key frame.
    pub(super) number: u16,
    pub(super) order: u16,
    /// Two key frames after each other have different ones.
    pub(super) key: u16,
}

/// What comes before a picture, with a start code, and how many bits it has. The driver goes
/// on where it ends.
pub(super) fn slice(frame: Frame, profile: Profile) -> (Vec<u8>, usize) {
    /// All slices of the picture are of the same kind.
    const ALL: u32 = 5;
    let mut to = Writer::default();
    to.bits(if frame.is_key { KEY } else { OTHER }.into(), 8);
    to.number(0);
    to.number(ALL + if frame.is_key { 2 } else { 0 });
    to.number(0);
    to.bits(frame.number.into(), FRAME_BITS);
    if frame.is_key {
        to.number(frame.key.into());
    }
    to.bits(frame.order.into(), ORDER_BITS);
    // As many pictures to look at as was said, in the usual order, and the usual ones go. A
    // key frame keeps nothing of before.
    to.bits(0, if frame.is_key { 2 } else { 3 });
    if profile == Profile::High && !frame.is_key {
        to.number(0);
    }
    // The quantizer and the smoothing of edges are as was said.
    for _ in 0..4 {
        to.number(0);
    }

    let (bytes, count) = to.finish();
    let escaped = escape(&bytes);
    let more = (escaped.len() - bytes.len() + START.len()) * 8;
    ([&START[..], &escaped].concat(), count + more)
}

fn part(kind: u8, mut content: Writer) -> Vec<u8> {
    content.end();
    let (bytes, _) = content.finish();
    [&START[..], &[kind], &escape(&bytes)].concat()
}

/// Makes the driver's own description of the pictures say what the colours mean, and leaves
/// out the zeros that some fill up with. Everything else stays, also a description that cannot
/// be read.
pub(super) fn described(bytes: &[u8]) -> Vec<u8> {
    let mut done = Vec::with_capacity(bytes.len() + 16);
    for (code, content) in parts(bytes) {
        done.extend(code);
        match with_description(content).filter(|_| is_kind(content, SEQUENCE)) {
            Some(own) => done.extend(own),
            None => done.extend(content),
        }
    }
    done
}

/// Only what is common to all pictures.
pub(super) fn common(bytes: &[u8]) -> Vec<u8> {
    let parts =
        parts(bytes).filter(|(_, content)| is_kind(content, SEQUENCE) || is_kind(content, PICTURE));
    parts
        .flat_map(|(code, content)| code.iter().chain(content))
        .copied()
        .collect()
}

fn is_kind(content: &[u8], kind: u8) -> bool {
    content
        .first()
        .is_some_and(|first| first & KIND == kind & KIND)
}

/// The parts of a stream, each with its start code before it. None ends with a zero.
fn parts(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let code = &START[1..];
    let mut starts = bytes
        .windows(code.len())
        .enumerate()
        .filter(move |(_, window)| *window == code)
        .map(|(at, _)| at)
        .chain([bytes.len()])
        .peekable();
    std::iter::from_fn(move || {
        let start = starts.next()?;
        let next = *starts.peek()?;
        // The first code of a picture is one zero longer.
        let long = start - usize::from(start > 0 && bytes[start - 1] == 0);
        let content = &bytes[start + code.len()..next];
        let length = content.iter().rposition(|&byte| byte != 0);
        let content = &content[..length.map_or(0, |last| last + 1)];
        Some((&bytes[long..start + code.len()], content))
    })
}

fn with_description(part: &[u8]) -> Option<Vec<u8>> {
    let (kind, content) = part.split_first()?;
    let content = unescape(content);
    let mut from = Reader::new(&content);
    let references = skip_to_description(&mut from)?;

    let mut to = Writer::default();
    let mut again = Reader::new(&content);
    for _ in 0..from.at {
        to.bit(again.bit()?);
    }
    describe(&mut to, references);
    to.end();
    let (bytes, _) = to.finish();
    Some([&[*kind], &escape(&bytes)[..]].concat())
}

/// Reads up to where the description begins, and says how many pictures others can be made
/// of. `None` if there is something that this does not know.
fn skip_to_description(from: &mut Reader<'_>) -> Option<u32> {
    /// The profiles that say more about colour.
    const MORE: [u32; 4] = [100, 110, 122, 244];
    let profile = from.bits(8)?;
    from.bits(16)?;
    from.number()?;
    if MORE.contains(&profile) {
        let colour = from.number()?;
        from.number()?;
        from.number()?;
        from.bit()?;
        let has_scaling = from.bit()?;
        if colour != 1 || has_scaling {
            return None;
        }
    }
    from.number()?;
    match from.number()? {
        0 => {
            from.number()?;
        }
        2 => {}
        _ => return None,
    }
    let references = from.number()?;
    from.bit()?;
    from.number()?;
    from.number()?;
    let is_whole = from.bit()?;
    if !is_whole {
        from.bit()?;
    }
    from.bit()?;
    if from.bit()? {
        for _ in 0..4 {
            from.number()?;
        }
    }
    Some(references)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::annex_b;

    fn setup(size: Size, rate: u32, bitrate: u32, profile: Profile) -> EncoderSetup {
        EncoderSetup {
            size,
            rate,
            bitrate,
            is_screen: true,
            profile,
        }
    }

    const FULL_HD: Size = Size::new(1920, 1080);

    #[rstest]
    #[case::small(Size::new(640, 360), 30, 1_000_000, 30)]
    #[case::hd(Size::new(1280, 720), 30, 2_000_000, 31)]
    #[case::full_hd(FULL_HD, 30, 4_000_000, 40)]
    #[case::fast(FULL_HD, 60, 8_000_000, 42)]
    #[case::many_bits(FULL_HD, 30, 60_000_000, 50)]
    #[case::large(Size::new(3840, 2160), 60, 30_000_000, 52)]
    fn the_level_is_the_least_that_fits(
        #[case] size: Size,
        #[case] rate: u32,
        #[case] bitrate: u32,
        #[case] expected: u8,
    ) {
        let setup = setup(size, rate, bitrate, Profile::High);
        assert_eq!(level(&setup), expected);
    }

    #[rstest]
    fn what_was_written_can_be_read_up_to_the_description(
        #[values(Profile::High, Profile::ConstrainedBaseline)] profile: Profile,
        #[values(FULL_HD, Size::new(1280, 720))] size: Size,
    ) {
        let written = sequence(&setup(size, 30, 1_000_000, profile));
        assert!(annex_b::has_sequence(profile, &written));
        let content = unescape(&written[5..]);
        let mut from = Reader::new(&content);

        assert_eq!(skip_to_description(&mut from), Some(REFERENCES));
        assert_eq!(from.bit(), Some(true));
        assert_eq!(from.bits(3), Some(0b001));
        assert_eq!(from.bits(3), Some(NO_KIND));
        assert_eq!(from.bits(2), Some(0b01));
        assert_eq!(from.bits(24), Some(0x01_0101));
    }

    #[test]
    fn a_description_takes_the_place_of_another_one() {
        let written = sequence(&setup(FULL_HD, 30, 1_000_000, Profile::High));
        let rest = [picture(Profile::High), vec![0, 0, 1, 0x65, 0x88, 0, 0, 3]].concat();
        // The same without any description.
        let content = unescape(&written[5..]);
        let mut from = Reader::new(&content);
        skip_to_description(&mut from).unwrap();
        let mut to = Writer::default();
        let mut again = Reader::new(&content);
        for _ in 0..from.at {
            to.bit(again.bit().unwrap());
        }
        to.bit(false);
        let bare = part(SEQUENCE, to);
        assert_ne!(bare, written);

        for own in [bare, written.clone()] {
            let stream = [own, rest.clone()].concat();
            assert_eq!(described(&stream), [written.clone(), rest.clone()].concat());
        }
    }

    #[test]
    fn what_is_common_to_all_pictures_is_found_without_what_fills_it_up() {
        let common_parts = [
            sequence(&setup(FULL_HD, 30, 1_000_000, Profile::High)),
            picture(Profile::High),
        ]
        .concat();
        let stream = [&common_parts[..], &[0; 9], &[0, 0, 1, 0x65, 0x88, 7]].concat();

        assert_eq!(common(&stream), common_parts);
        assert_eq!(
            described(&stream),
            [&common_parts[..], &[0, 0, 0, 1, 0x65, 0x88, 7]].concat()
        );
    }

    #[rstest]
    #[case::cut_off(&[0, 0, 0, 1, 0x67, 100, 7])]
    #[case::another_order(&[0, 0, 0, 1, 0x67, 66, 0, 30, 0b1101_0000])]
    #[case::only_a_picture(&[0, 0, 1, 0x41, 1, 2, 3])]
    #[case::nothing(&[])]
    fn what_cannot_be_read_stays(#[case] bytes: &[u8]) {
        assert_eq!(described(bytes), bytes);
    }

    #[test]
    fn a_picture_begins_with_its_numbers() {
        let frame = Frame {
            is_key: false,
            number: 7,
            order: 14,
            key: 0,
        };
        let (bytes, count) = slice(frame, Profile::High);
        assert_eq!(bytes[..5], [0, 0, 0, 1, OTHER]);
        assert_eq!(bytes.len(), count.div_ceil(8));

        let content = unescape(&bytes[5..]);
        let mut from = Reader::new(&content);
        assert_eq!([(); 3].map(|()| from.number()), [Some(0), Some(5), Some(0)]);
        assert_eq!(from.bits(FRAME_BITS), Some(7));
        assert_eq!(from.bits(ORDER_BITS), Some(14));
    }
}
