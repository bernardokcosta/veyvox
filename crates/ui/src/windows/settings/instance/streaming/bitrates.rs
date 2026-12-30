//! How many bits a shared screen gets for its size and its pictures per second.

use std::collections::BTreeMap;

use serde_json::{Number, Value, json};
use veyvox_protocol::{
    Patch,
    admin::{FRAMERATES, RESOLUTIONS},
};

/// What is usual in kbit/s, for each of [`RESOLUTIONS`] and in it each of [`FRAMERATES`].
/// The clients have the same table.
const USUAL: [[u32; 6]; 5] = [
    [1500, 2000, 2500, 2800, 3200, 4000],
    [3000, 3500, 4000, 4500, 5000, 6000],
    [6000, 7000, 8000, 9000, 10_000, 12_000],
    [10_000, 12_000, 14_000, 16_000, 18_000, 22_000],
    [20_000, 24_000, 28_000, 32_000, 38_000, 45_000],
];
/// For a size nobody has a value for.
const OTHERWISE: u32 = 8000;

/// Lines, and pictures per second.
pub(super) type Cell = (i64, i64);

pub(super) fn usual((lines, framerate): Cell) -> u32 {
    let row = RESOLUTIONS.iter().position(|it| *it == lines);
    let column = FRAMERATES.iter().position(|it| *it == framerate);
    match (row, column) {
        (Some(row), Some(column)) => USUAL[row][column],
        _ => OTHERWISE,
    }
}

/// The whole table, as somebody changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bitrates(BTreeMap<Cell, u32>);

impl Bitrates {
    /// The usual ones, except where the server has others.
    pub(super) fn of(others: Option<&BTreeMap<String, Number>>) -> Self {
        let cells = RESOLUTIONS
            .iter()
            .flat_map(|lines| FRAMERATES.iter().map(|framerate| (*lines, *framerate)));
        Self(
            cells
                .map(|cell| {
                    let other = others
                        .and_then(|others| others.get(&name(cell)))
                        .and_then(Number::as_f64)
                        .map(whole);
                    (cell, other.unwrap_or_else(|| usual(cell)))
                })
                .collect(),
        )
    }

    pub(super) fn get(&self, cell: Cell) -> u32 {
        self.0.get(&cell).copied().unwrap_or_else(|| usual(cell))
    }

    pub(super) fn set(&mut self, cell: Cell, kbps: u32) {
        self.0.insert(cell, kbps);
    }

    pub(super) fn is_usual(&self) -> bool {
        self.0.iter().all(|(cell, kbps)| *kbps == usual(*cell))
    }

    /// Whether one of them is more than anybody may use.
    pub(super) fn exceeds(&self, most: i64) -> bool {
        self.0.values().any(|kbps| i64::from(*kbps) > most)
    }

    pub(super) fn times(&self, factor: f64) -> Self {
        let scaled = |(cell, kbps): (&Cell, &u32)| (*cell, whole(f64::from(*kbps) * factor));
        Self(self.0.iter().map(scaled).collect())
    }

    /// Only those that are not usual, which is how the server keeps them.
    pub(super) fn change(&self) -> Patch<Value> {
        let others: serde_json::Map<_, _> = self
            .0
            .iter()
            .filter(|(cell, kbps)| **kbps != usual(**cell))
            .map(|(cell, kbps)| (name(*cell), json!(kbps)))
            .collect();
        if others.is_empty() {
            Patch::Clear
        } else {
            Patch::Set(Value::Object(others))
        }
    }
}

fn name((lines, framerate): Cell) -> String {
    format!("{lines}_{framerate}")
}

fn whole(kbps: f64) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "what does not fit becomes the nearest that does"
    )]
    let whole = kbps.round() as u32;
    whole
}

/// What somebody typed as Mbit/s, in kbit/s.
pub(super) fn from_megabits(text: &str) -> Option<u32> {
    let megabits: f64 = text.trim().parse().ok()?;
    let is_sensible = megabits.is_finite() && megabits > 0.0;
    is_sensible.then(|| whole(megabits * 1000.0))
}

/// `8.0`
pub(super) fn in_megabits(kbps: u32) -> String {
    format!("{:.1}", f64::from(kbps) / 1000.0)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn others(cells: &[(&str, u32)]) -> BTreeMap<String, Number> {
        cells
            .iter()
            .map(|(name, kbps)| ((*name).to_owned(), Number::from(*kbps)))
            .collect()
    }

    #[test]
    fn what_the_server_does_not_say_is_usual() {
        let bitrates = Bitrates::of(Some(&others(&[("1080_60", 9000)])));

        assert_eq!(bitrates.get((1080, 60)), 9000);
        assert_eq!(bitrates.get((2160, 120)), 45_000);
        assert!(!bitrates.is_usual());
        assert!(Bitrates::of(None).is_usual());
    }

    #[test]
    fn only_what_is_not_usual_is_sent() {
        let mut bitrates = Bitrates::of(None);
        assert_eq!(bitrates.change(), Patch::Clear);

        bitrates.set((720, 30), 3500);
        assert_eq!(bitrates.change(), Patch::Set(json!({ "720_30": 3500 })));
    }

    #[test]
    fn all_of_them_grow_together() {
        let bitrates = Bitrates::of(None).times(1.05);

        assert_eq!(bitrates.get((540, 30)), 1575);
        assert_eq!(bitrates.get((540, 75)), 2940);
        assert!(bitrates.exceeds(47_000));
        assert!(!bitrates.exceeds(47_250));
    }

    #[rstest]
    #[case("8.25", Some(8250))]
    #[case(" 3 ", Some(3000))]
    #[case("0", None)]
    #[case("-1", None)]
    #[case("much", None)]
    fn megabits_are_typed_with_decimals(#[case] text: &str, #[case] expected: Option<u32>) {
        assert_eq!(from_megabits(text), expected);
    }
}
