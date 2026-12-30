//! What the server works out from what a bot says about its commands.

use serde_json::Number;
use veyvox_protocol::commands::OptionKind;

/// The largest whole number every client can hold.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A number as JavaScript has them, if `kind` takes it. A whole one is written as one.
pub(super) fn number(value: &serde_json::Value, kind: OptionKind) -> Option<Number> {
    let number = value.as_number()?;
    if kind != OptionKind::Integer {
        return Some(number.clone());
    }

    let float = number.as_f64()?;
    #[expect(clippy::cast_possible_truncation, reason = "it is a safe integer")]
    let whole = float as i64;
    (float.fract() == 0.0 && float.abs() <= MAX_SAFE).then(|| whole.into())
}

pub(super) fn is_less(one: &Number, other: &Number) -> bool {
    one.as_f64() < other.as_f64()
}
