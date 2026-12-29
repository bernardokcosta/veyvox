//! Places in a text, as a browser and as Rust count them.

/// How many bytes are before a place that is counted in UTF-16. In the middle of a letter
/// it is the start of that.
pub(crate) fn bytes_before(text: &str, units: u32) -> usize {
    let mut left = units as usize;
    for (at, letter) in text.char_indices() {
        let length = letter.len_utf16();
        if left < length {
            return at;
        }
        left -= length;
    }
    text.len()
}

/// How many units of UTF-16 are before a place that is counted in bytes.
pub(crate) fn units_before(text: &str, bytes: usize) -> u32 {
    let units: usize = text
        .char_indices()
        .take_while(|(at, _)| *at < bytes)
        .map(|(_, letter)| letter.len_utf16())
        .sum();
    u32::try_from(units).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_the_same_in_both_ways_to_count() {
        let text = "aé😀b";
        for (units, bytes) in [(0, 0), (1, 1), (2, 3), (4, 7), (5, 8)] {
            assert_eq!(bytes_before(text, units), bytes);
            assert_eq!(units_before(text, bytes), units);
        }
    }

    #[test]
    fn a_place_in_the_middle_of_a_letter_is_its_start() {
        assert_eq!(bytes_before("a😀", 2), 1);
    }

    #[test]
    fn behind_the_end_is_the_end() {
        assert_eq!(bytes_before("aé", 9), 3);
        assert_eq!(units_before("aé", 9), 2);
    }
}
