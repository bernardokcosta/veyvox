//! What our own page and the app say to each other, as `pages/port.js` writes it.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use veyvox_pages::bridge::ToPage;

/// What was said as JSON, and the bytes of it. `None` if it is not from `port.js`.
pub(crate) fn read(text: &str) -> Option<(String, Option<Vec<u8>>)> {
    let (bytes, json) = text.split_once('\n')?;
    let bytes = match bytes {
        "" => None,
        bytes => Some(BASE64_STANDARD.decode(bytes).ok()?),
    };
    Some((json.to_owned(), bytes))
}

pub(crate) fn write(message: ToPage) -> String {
    let (json, bytes) = message.write();
    let mut text = bytes.map_or_else(String::new, |bytes| BASE64_STANDARD.encode(bytes));
    text.push('\n');
    text.push_str(&json);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_game_says_has_its_bytes_beside() {
        let said = read("AAH/\n{\"type\":\"a\\nb\"}").unwrap();

        assert_eq!(said.0, "{\"type\":\"a\\nb\"}");
        assert_eq!(said.1.as_deref(), Some(&[0, 1, 255][..]));
        assert_eq!(read("\n{}").unwrap().1, None);
    }

    #[test]
    fn anything_else_is_nothing() {
        for text in ["", "{}", "?\n{}"] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn json_begins_after_the_first_line() {
        let text = write(ToPage::Shut);

        assert!(text.starts_with("\n{"), "{text}");
    }
}
