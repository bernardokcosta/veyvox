//! Which pictures this program takes from `PipeWire`.

use super::pod::{Choice, Value, object, read};
use crate::{Size, pixels::Order};

/// What an object is about.
const FORMAT: u32 = 0x4_0003;
const BUFFERS: u32 = 0x4_0004;
const META: u32 = 0x4_0005;

/// Which list a parameter belongs to.
pub(super) const POSSIBLE_FORMATS: u32 = 3;
pub(super) const CHOSEN_FORMAT: u32 = 4;
const CHOSEN_BUFFERS: u32 = 5;
const CHOSEN_META: u32 = 6;

/// What a value of a format is.
mod key {
    pub(super) const MEDIA_TYPE: u32 = 1;
    pub(super) const MEDIA_SUBTYPE: u32 = 2;
    pub(super) const FORMAT: u32 = 0x2_0001;
    pub(super) const SIZE: u32 = 0x2_0003;
    pub(super) const RATE: u32 = 0x2_0004;
    pub(super) const MOST_RATE: u32 = 0x2_0005;
}

const VIDEO: Value = Value::Id(2);
const RAW: Value = Value::Id(1);

/// The formats of pixels, the most usual first. Those with a fourth number for how solid a
/// pixel is come after those without.
const ORDERS: [(u32, Order); 4] = [
    (8, Order::Bgrx),
    (7, Order::Rgbx),
    (12, Order::Bgrx),
    (11, Order::Rgbx),
];

/// What a value of the buffers is.
const COUNT: u32 = 1;
const MEMORY: u32 = 6;
/// Memory of this computer, however it is given.
const ANY_MEMORY: i32 = 1 << 1 | 1 << 2;

/// What belongs to a picture besides its pixels.
pub(super) const HEADER: u32 = 1;
pub(super) const CROP: u32 = 2;
const META_TYPE: u32 = 1;
const META_SIZE: u32 = 2;
const HEADER_SIZE: i32 = 32;
const CROP_SIZE: i32 = 16;

/// The largest side a picture can have.
const LARGEST: Size = Size::new(16_384, 16_384);
/// The fastest screens there are.
const FASTEST: u32 = 1000;

/// What can be taken: any size, whenever something changes, but not more often than this. The
/// pixels have to be in memory, which is said by not saying anything about graphics cards.
pub(super) fn possible(rate: u32) -> Vec<u8> {
    let formats = ORDERS.map(|(number, _)| Value::Id(number));
    let rate = Value::Rate(rate.clamp(1, FASTEST), 1);
    object(
        FORMAT,
        POSSIBLE_FORMATS,
        &[
            (key::MEDIA_TYPE, Choice::Only(VIDEO)),
            (key::MEDIA_SUBTYPE, Choice::Only(RAW)),
            (key::FORMAT, Choice::AnyOf(&formats)),
            (
                key::SIZE,
                Choice::Range(
                    Value::Size(Size::new(1920, 1080)),
                    Value::Size(Size::new(1, 1)),
                    Value::Size(LARGEST),
                ),
            ),
            (
                key::RATE,
                Choice::Range(
                    Value::Rate(0, 1),
                    Value::Rate(0, 1),
                    Value::Rate(FASTEST, 1),
                ),
            ),
            (
                key::MOST_RATE,
                Choice::Range(rate, Value::Rate(1, 1), Value::Rate(FASTEST, 1)),
            ),
        ],
    )
}

/// How the pictures are that both sides agreed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Format {
    pub(super) size: Size,
    pub(super) order: Order,
}

impl Format {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let (mut size, mut order) = (None, None);
        for (key, value) in read(bytes) {
            match (key, value) {
                (key::SIZE, Value::Size(value)) => size = Some(value),
                (key::FORMAT, Value::Id(value)) => {
                    order = ORDERS.iter().find(|(number, _)| *number == value);
                }
                _ => {}
            }
        }
        Some(Self {
            size: size.filter(|size| !size.is_empty())?,
            order: order?.1,
        })
    }
}

/// How the pictures are to be given: so many places for them, in memory, and with what
/// belongs to them.
pub(super) fn wanted() -> [Vec<u8>; 3] {
    let count = [4, 2, 16].map(Value::Int);
    let meta = |kind: u32, size: i32| {
        object(
            META,
            CHOSEN_META,
            &[
                (META_TYPE, Choice::Only(Value::Id(kind))),
                (META_SIZE, Choice::Only(Value::Int(size))),
            ],
        )
    };
    [
        object(
            BUFFERS,
            CHOSEN_BUFFERS,
            &[
                (COUNT, Choice::Range(count[0], count[1], count[2])),
                (MEMORY, Choice::Flags(Value::Int(ANY_MEMORY))),
            ],
        ),
        meta(HEADER, HEADER_SIZE),
        meta(CROP, CROP_SIZE),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_says_how_large_a_picture_is_and_where_its_colours_are() {
        let chosen = object(
            FORMAT,
            CHOSEN_FORMAT,
            &[
                (key::MEDIA_TYPE, Choice::Only(VIDEO)),
                (key::FORMAT, Choice::Only(Value::Id(11))),
                (key::SIZE, Choice::Only(Value::Size(Size::new(800, 600)))),
            ],
        );

        let format = Format {
            size: Size::new(800, 600),
            order: Order::Rgbx,
        };
        assert_eq!(Format::read(&chosen), Some(format));
    }

    #[test]
    fn a_format_nobody_asked_for_is_none() {
        let size = Choice::Only(Value::Size(Size::new(800, 600)));
        let chosen = object(
            FORMAT,
            CHOSEN_FORMAT,
            &[
                (key::FORMAT, Choice::Only(Value::Id(23))),
                (key::SIZE, size),
            ],
        );

        assert_eq!(Format::read(&chosen), None);
        assert_eq!(Format::read(&[]), None);
    }
}
