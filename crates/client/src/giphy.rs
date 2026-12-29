//! GIPHY. It does not let a server ask for others, so every client asks for itself, with a
//! key the server gives it. See `docs/systems/embeds.md`.

use std::sync::LazyLock;

use reqwest::Client;
use serde::Deserialize;
use url::Url;
use veyvox_protocol::{Gif, GifPage};

use crate::api::{Answer, Failure, GIF_PAGE, PATIENCE};

#[expect(clippy::expect_used, reason = "it is always the same address")]
static SERVICE: LazyLock<Url> =
    LazyLock::new(|| Url::parse("https://api.giphy.com").expect("it is an address"));
const TRENDING: &str = "/v1/gifs/trending";
const SEARCH: &str = "/v1/gifs/search";
/// More characters are refused.
const MAX_WORDS: usize = 50;
const RATING: &str = "pg-13";
/// How far one can go.
const MAX_OFFSET_SEARCH: usize = 4999;
const MAX_OFFSET_TRENDING: usize = 499;

/// Looks for moving pictures, or without words for what others look for. `page` is from
/// the answer before, and `language` one of the interface.
///
/// # Errors
///
/// [`Failure::Unreachable`] if there is no answer, or none that says something.
pub async fn gifs(
    http: &Client,
    key: &str,
    words: &str,
    page: Option<&str>,
    language: &str,
) -> Answer<GifPage> {
    let words = words.trim();
    let answer = http
        .get(address(key, words, page, language))
        .timeout(PATIENCE)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status);
    // No error is logged: the address has the key in it.
    let answer = answer.map_err(|_| Failure::Unreachable)?;
    let text = answer.bytes().await.map_err(|_| Failure::Unreachable)?;
    let found: Found = serde_json::from_slice(&text).map_err(|_| Failure::Unreadable)?;
    let last = if words.is_empty() {
        MAX_OFFSET_TRENDING
    } else {
        MAX_OFFSET_SEARCH
    };
    // During an outage it can answer with nothing in it.
    found.into_page(last).ok_or(Failure::Unreadable)
}

fn address(key: &str, words: &str, page: Option<&str>, language: &str) -> Url {
    let mut url = SERVICE.clone();
    url.set_path(if words.is_empty() { TRENDING } else { SEARCH });
    let mut query = url.query_pairs_mut();
    query
        .append_pair("api_key", key)
        .append_pair("limit", &GIF_PAGE.to_string())
        .append_pair("offset", page.unwrap_or("0"))
        .append_pair("rating", RATING)
        .append_pair("bundle", "messaging_non_clips");
    if !words.is_empty() {
        let words: String = words.chars().take(MAX_WORDS).collect();
        let language = match language {
            "zh" => "zh-CN",
            "nb" => "no",
            other => other,
        };
        query.append_pair("q", &words).append_pair("lang", language);
    }
    drop(query);
    url
}

#[derive(Deserialize)]
struct Found {
    data: Option<Vec<Picture>>,
    pagination: Option<Place>,
}

#[derive(Deserialize)]
struct Place {
    offset: usize,
    count: usize,
    total_count: Option<usize>,
}

#[derive(Deserialize)]
struct Picture {
    id: String,
    title: Option<String>,
    images: Option<Sizes>,
}

#[derive(Deserialize)]
struct Sizes {
    original: Option<File>,
    downsized_medium: Option<File>,
    fixed_width: Option<File>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct File {
    url: String,
    webp: String,
    width: String,
    height: String,
}

#[expect(clippy::ptr_arg, reason = "`filter` of an `Option<String>` gives it")]
fn not_empty(address: &String) -> bool {
    !address.is_empty()
}

impl Picture {
    /// Their addresses have to be used as they are.
    fn view(self) -> Option<Gif> {
        let Sizes {
            original,
            downsized_medium,
            fixed_width,
        } = self.images?;
        let small = fixed_width?;
        let preview_url = [small.webp, small.url].into_iter().find(not_empty)?;
        let original = original.unwrap_or_default();
        let medium = downsized_medium.unwrap_or_default();
        let url = [original.webp, medium.url, original.url]
            .into_iter()
            .find(not_empty)?;
        Some(Gif {
            id: self.id,
            title: self.title.unwrap_or_default(),
            preview_url,
            url,
            width: small.width.parse().unwrap_or_default(),
            height: small.height.parse().unwrap_or_default(),
        })
    }
}

impl Found {
    fn into_page(self, last: usize) -> Option<GifPage> {
        let (data, place) = (self.data?, self.pagination?);
        let next = place.offset + place.count;
        let is_more = place
            .total_count
            .map_or(place.count >= GIF_PAGE, |total| next < total);
        let has_next = place.count > 0 && next <= last && is_more;
        Some(GifPage {
            results: data.into_iter().filter_map(Picture::view).collect(),
            next: if has_next {
                next.to_string()
            } else {
                String::new()
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::*;

    fn page(value: Value) -> Option<GifPage> {
        let found: Found = serde_json::from_value(value).unwrap();
        found.into_page(100)
    }

    #[test]
    fn a_search_says_what_and_in_which_language() {
        let url = address("k&y", " cat ".trim(), Some("30"), "nb");

        assert_eq!(url.path(), "/v1/gifs/search");
        let query: Vec<_> = url.query_pairs().collect();
        assert!(query.contains(&("api_key".into(), "k&y".into())));
        assert!(query.contains(&("offset".into(), "30".into())));
        assert!(query.contains(&("q".into(), "cat".into())));
        assert!(query.contains(&("lang".into(), "no".into())));
        assert_eq!(address("k", "", None, "en").path(), "/v1/gifs/trending");
    }

    #[test]
    fn a_long_search_is_cut() {
        let url = address("k", &"a".repeat(80), None, "en");

        let mut query = url.query_pairs();
        let words = query.find(|(name, _)| name == "q").unwrap().1;
        assert_eq!(words.len(), MAX_WORDS);
    }

    #[test]
    fn a_picture_without_a_preview_is_left_out() {
        let found = page(json!({
            "data": [
                { "id": "1", "title": "Cat", "images": {
                    "fixed_width": { "webp": "small", "width": "200", "height": "100" },
                    "original": { "url": "large" },
                }},
                { "id": "2", "images": { "original": { "url": "large" } } },
                { "id": "3" },
            ],
            "pagination": { "offset": 0, "count": 3, "total_count": 3 },
        }));

        let expected = Gif {
            id: "1".into(),
            title: "Cat".into(),
            preview_url: "small".into(),
            url: "large".into(),
            width: 200,
            height: 100,
        };
        assert_eq!(
            found,
            Some(GifPage {
                results: vec![expected],
                next: String::new()
            })
        );
    }

    #[rstest]
    #[case::more(0, 30, Some(90), "30")]
    #[case::the_end(60, 30, Some(90), "")]
    #[case::nobody_counted(0, 30, None, "30")]
    #[case::nobody_counted_and_not_full(0, 29, None, "")]
    #[case::as_far_as_one_can_go(90, 30, Some(900), "")]
    fn the_next_page_begins_after_this_one(
        #[case] offset: usize,
        #[case] count: usize,
        #[case] total: Option<usize>,
        #[case] next: &str,
    ) {
        let place = json!({ "offset": offset, "count": count, "total_count": total });
        let found = page(json!({ "data": [], "pagination": place })).unwrap();

        assert_eq!(found.next, next);
    }

    #[test]
    fn an_answer_with_nothing_in_it_is_none() {
        assert_eq!(page(json!({})), None);
    }
}
