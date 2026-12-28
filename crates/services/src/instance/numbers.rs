//! Numbers in settings: whole ones within bounds, and lists of allowed ones.

use std::ops::RangeInclusive;

use serde_json::Value;
use veyvox_protocol::ErrorCode;

use crate::Refusal;

/// The number, if it is a whole one within `range`. Settings come as what somebody
/// typed, so `1.5` gets the answer that belongs to the field.
///
/// # Errors
///
/// Refuses with `code` and the bounds.
pub fn whole(value: f64, range: RangeInclusive<i64>, code: ErrorCode) -> Result<i64, Refusal> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "compared with the original right after"
    )]
    let number = value as i64;

    if range.contains(&number) && is_same(number, value) {
        Ok(number)
    } else {
        Err(out_of_range(&range, code))
    }
}

/// The refusal of a number outside of `range`.
pub fn out_of_range(range: &RangeInclusive<i64>, code: ErrorCode) -> Refusal {
    Refusal::new(code)
        .with("min", *range.start())
        .with("max", *range.end())
}

/// The numbers in `sent`, sorted and each once, or everything that is not in `allowed`
/// as text.
pub fn chosen(sent: &[Value], allowed: &[i64]) -> Result<Vec<i64>, String> {
    let is_allowed = |value: &&Value| {
        value
            .as_f64()
            .is_some_and(|number| allowed.iter().any(|allowed| is_same(*allowed, number)))
    };
    let others: Vec<_> = sent
        .iter()
        .filter(|value| !is_allowed(value))
        .map(plain)
        .collect();
    if !others.is_empty() {
        return Err(others.join(", "));
    }

    let is_chosen = |number: &i64| {
        sent.iter()
            .filter_map(Value::as_f64)
            .any(|value| is_same(*number, value))
    };
    Ok(allowed.iter().copied().filter(is_chosen).collect())
}

/// Whether both are the same number.
fn is_same(whole: i64, value: f64) -> bool {
    #[expect(
        clippy::cast_precision_loss,
        reason = "every setting is far below 2^53"
    )]
    let whole = whole as f64;
    whole.total_cmp(&value).is_eq()
}

/// The value without the quotes of a string.
fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// The numbers of a list in the database.
pub fn split(list: &str, allowed: &[i64]) -> Vec<i64> {
    list.split(',')
        .filter_map(|number| number.trim().parse().ok())
        .filter(|number| allowed.contains(number))
        .collect()
}

/// A list for the database, or for a text.
pub fn join<T: ToString>(numbers: &[T], between: &str) -> String {
    numbers
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(between)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[rstest]
    #[case::first(1.0, Some(1))]
    #[case::last(9.0, Some(9))]
    #[case::below(0.0, None)]
    #[case::above(10.0, None)]
    #[case::a_fraction(1.5, None)]
    #[case::not_a_number(f64::NAN, None)]
    #[case::endless(f64::INFINITY, None)]
    fn only_whole_numbers_within_the_bounds_are_taken(
        #[case] value: f64,
        #[case] expected: Option<i64>,
    ) {
        let code = ErrorCode::ValidationFailed;

        assert_eq!(whole(value, 1..=9, code).ok(), expected);
    }

    #[test]
    fn chosen_numbers_are_sorted_and_the_others_named() {
        let sent = [json!(60), json!(30), json!(60)];
        assert_eq!(chosen(&sent, &[30, 45, 60]).unwrap(), [30, 60]);

        let sent = [json!(60), json!(999), json!("fast")];
        assert_eq!(chosen(&sent, &[30, 45, 60]).unwrap_err(), "999, fast");
    }

    #[test]
    fn a_stored_list_is_read_without_what_is_no_longer_allowed() {
        assert_eq!(split("540, 720,999,x", &[540, 720]), [540, 720]);
        assert_eq!(join(&[540, 720], ","), "540,720");
    }
}
