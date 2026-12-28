//! How a sticker is written in a message: `sticker:` and the address of its picture.

use url::Url;

use crate::AssetId;

const PREFIX: &str = "sticker:";
const PATH: &str = "/api/stickers/assets/";
const ENDING: &str = ".webp";

/// The picture a text stands for, if the whole text is a sticker, of this instance or
/// another one.
pub(crate) fn asset_in(text: &str) -> Option<AssetId> {
    let address = text.strip_prefix(PREFIX)?;
    let url = Url::parse(address).ok()?;
    let is_plain = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.as_str() == address;

    let name = url.path().strip_prefix(PATH).filter(|_| is_plain)?;
    name.strip_suffix(ENDING)?.parse().ok()
}

/// How a picture is written on the instance at `origin`.
pub(super) fn token(origin: &str, id: &AssetId) -> String {
    format!("{PREFIX}{}", url(origin, id))
}

/// Where a picture is on the instance at `origin`.
pub(super) fn url(origin: &str, id: &AssetId) -> String {
    format!("{origin}{PATH}{}{ENDING}", id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_read_as_it_was_written() {
        let id: AssetId = "0a".repeat(32).parse().unwrap();

        for origin in ["https://chat.example.com", "http://192.0.2.1:8080"] {
            assert_eq!(asset_in(&token(origin, &id)), Some(id.clone()));
        }
    }

    #[test]
    fn anything_else_is_no_sticker() {
        let id: AssetId = "0a".repeat(32).parse().unwrap();
        for text in [
            url("https://chat.example.com", &id),
            format!("{} ", token("https://chat.example.com", &id)),
            format!("{}?x=1", token("https://chat.example.com", &id)),
            token("https://chat.example.com/sub", &id),
            token("javascript:", &id),
            token("https://alice@chat.example.com", &id),
            "sticker:https://chat.example.com/api/stickers/assets/0a.webp".to_owned(),
            "👍".to_owned(),
        ] {
            assert_eq!(asset_in(&text), None, "{text}");
        }
    }
}
