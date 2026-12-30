//! How `PipeWire` writes what both sides agree on: small values, each with its length and
//! kind before it.

use crate::Size;

/// The kinds of values.
mod kind {
    pub(super) const ID: u32 = 3;
    pub(super) const INT: u32 = 4;
    pub(super) const RECTANGLE: u32 = 10;
    pub(super) const FRACTION: u32 = 11;
    pub(super) const OBJECT: u32 = 15;
    pub(super) const CHOICE: u32 = 19;
}

/// Values begin at multiples of this.
const EVEN: usize = 8;
/// The length and the kind.
const HEAD: usize = 8;

/// A value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Value {
    /// One of a list of names.
    Id(u32),
    Int(i32),
    Size(Size),
    /// So many times in so many seconds.
    Rate(u32, u32),
}

impl Value {
    fn kind(self) -> u32 {
        match self {
            Self::Id(_) => kind::ID,
            Self::Int(_) => kind::INT,
            Self::Size(_) => kind::RECTANGLE,
            Self::Rate(..) => kind::FRACTION,
        }
    }

    fn write(self, into: &mut Vec<u8>) {
        let (first, second) = match self {
            Self::Id(id) => (id, None),
            Self::Int(int) => (int.cast_unsigned(), None),
            Self::Size(size) => (size.width, Some(size.height)),
            Self::Rate(times, seconds) => (times, Some(seconds)),
        };
        into.extend(first.to_ne_bytes());
        into.extend(second.into_iter().flat_map(u32::to_ne_bytes));
    }

    fn read(kind: u32, bytes: &[u8]) -> Option<Self> {
        let first = number(bytes, 0)?;
        match kind {
            kind::ID => Some(Self::Id(first)),
            kind::INT => Some(Self::Int(first.cast_signed())),
            kind::RECTANGLE => Some(Self::Size(Size::new(first, number(bytes, 4)?))),
            kind::FRACTION => Some(Self::Rate(first, number(bytes, 4)?)),
            _ => None,
        }
    }
}

/// What is good for one side.
#[derive(Debug, Clone, Copy)]
pub(super) enum Choice<'a> {
    Only(Value),
    /// The best one, the least and the most.
    Range(Value, Value, Value),
    /// Any of these, the best one first.
    AnyOf(&'a [Value]),
    /// All of these bits.
    Flags(Value),
}

/// Writes an object: values with a number each, which says what they are.
pub(super) fn object(kind: u32, id: u32, values: &[(u32, Choice<'_>)]) -> Vec<u8> {
    let mut body = numbers(&[kind, id]);
    for (key, choice) in values {
        // The second one is for flags, and there are none.
        body.extend(numbers(&[*key, 0]));
        body.extend(chosen(*choice));
    }
    with_head(kind::OBJECT, body)
}

fn chosen(choice: Choice<'_>) -> Vec<u8> {
    let (way, all) = match choice {
        Choice::Only(value) => {
            let mut body = Vec::new();
            value.write(&mut body);
            return with_head(value.kind(), body);
        }
        Choice::Range(best, least, most) => (1, vec![best, least, most]),
        // The best one is there twice: once as the best one, once in the list.
        Choice::AnyOf(all) => (3, all.first().into_iter().chain(all).copied().collect()),
        Choice::Flags(value) => (4, vec![value]),
    };
    let mut values = Vec::new();
    for value in &all {
        value.write(&mut values);
    }
    let kind = all.first().map_or(0, |value| value.kind());
    let length = length(values.len() / all.len().max(1));
    let mut body = numbers(&[way, 0, length, kind]);
    body.extend(values);
    with_head(kind::CHOICE, body)
}

fn with_head(kind: u32, body: Vec<u8>) -> Vec<u8> {
    let mut whole = numbers(&[length(body.len()), kind]);
    whole.extend(body);
    whole.resize(whole.len().next_multiple_of(EVEN), 0);
    whole
}

fn length(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|number| number.to_ne_bytes()).collect()
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_ne_bytes(*bytes))
}

/// Reads an object: what each number has, and the first value where there are several.
pub(super) fn read(bytes: &[u8]) -> Vec<(u32, Value)> {
    let mut found = Vec::new();
    let Some((kind::OBJECT, body, _)) = next(bytes) else {
        return found;
    };
    let mut rest = body.get(HEAD..).unwrap_or_default();
    while let Some((key, after)) = number(rest, 0).zip(rest.get(HEAD..)) {
        let Some((kind, value, after)) = next(after) else {
            break;
        };
        let value = if kind == kind::CHOICE {
            number(value, 12)
                .zip(value.get(16..))
                .and_then(|(kind, values)| Value::read(kind, values))
        } else {
            Value::read(kind, value)
        };
        found.extend(value.map(|value| (key, value)));
        rest = after;
    }
    found
}

/// The kind and the body of the next value, and what comes after it.
fn next(bytes: &[u8]) -> Option<(u32, &[u8], &[u8])> {
    let length = usize::try_from(number(bytes, 0)?).ok()?;
    let kind = number(bytes, 4)?;
    let end = HEAD.checked_add(length)?;
    let body = bytes.get(HEAD..end)?;
    let after = bytes.get(end.checked_next_multiple_of(EVEN)?..);
    Some((kind, body, after.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_is_written_as_pipewire_reads_it() {
        let written = object(0x4_0003, 3, &[(1, Choice::Only(Value::Id(2)))]);

        let expected = [32, 15, 0x4_0003, 3, 1, 0, 4, 3, 2, 0];
        assert_eq!(written, numbers(&expected));
    }

    #[test]
    fn a_choice_begins_with_the_best_one() {
        let of = |rate| Value::Rate(rate, 1);
        let range = object(5, 3, &[(9, Choice::Range(of(60), of(0), of(240)))]);
        let any = object(5, 3, &[(9, Choice::AnyOf(&[Value::Id(8), Value::Id(7)]))]);

        let expected = [64, 15, 5, 3, 9, 0, 40, 19, 1, 0, 8, 11, 60, 1, 0, 1, 240, 1];
        assert_eq!(range, numbers(&expected));
        let expected = [56, 15, 5, 3, 9, 0, 28, 19, 3, 0, 4, 3, 8, 8, 7, 0];
        assert_eq!(any, numbers(&expected));
    }

    #[test]
    fn what_was_written_can_be_read() {
        let size = Value::Size(Size::new(1920, 1080));
        let written = object(
            0x4_0003,
            4,
            &[
                (1, Choice::Only(Value::Id(2))),
                (2, Choice::AnyOf(&[Value::Id(8), Value::Id(7)])),
                (3, Choice::Only(size)),
                (4, Choice::Flags(Value::Int(6))),
            ],
        );

        let expected = [
            (1, Value::Id(2)),
            (2, Value::Id(8)),
            (3, size),
            (4, Value::Int(6)),
        ];
        assert_eq!(read(&written), expected);
        for length in 0..written.len() {
            assert!(read(&written[..length]).len() <= expected.len());
        }
    }
}
