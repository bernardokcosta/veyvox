//! Searching for moving pictures with Klipy.
//!
//! The key an admin set stays on the server. GIPHY forbids asking for somebody else,
//! so its key goes to the clients, which ask it themselves.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use url::Url;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;

use crate::{App, Failure, Result, outbound::Wish};

const PATIENCE: Duration = Duration::from_secs(10);
/// The largest answer that is read.
const MAX_ANSWER: usize = 2 * 1024 * 1024;
const DEFAULT_COUNT: u32 = 24;
const MAX_COUNT: u32 = 50;

/// Which searches there are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GifAvailability {
    enabled: bool,
    klipy: bool,
    giphy_api_key: Option<String>,
}

/// What somebody looks for. Without words it is what others look for.
#[derive(Debug, Clone, Default)]
pub struct GifQuestion {
    /// The words.
    pub words: Option<String>,
    /// How many at once.
    pub count: Option<u32>,
    /// Where the last answer ended.
    pub page: Option<u32>,
}

/// Some of what was found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GifPage {
    results: Vec<Gif>,
    /// How to ask for more, empty at the end.
    next: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Gif {
    id: String,
    title: String,
    preview_url: String,
    url: String,
    width: i64,
    height: i64,
}

#[derive(Default)]
struct Keys {
    klipy: Option<String>,
    giphy: Option<String>,
}

impl App {
    /// Which searches admins set up.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn gif_availability(&self) -> Result<GifAvailability> {
        let keys = self.gif_keys().await?;
        Ok(GifAvailability {
            enabled: keys.klipy.is_some() || keys.giphy.is_some(),
            klipy: keys.klipy.is_some(),
            giphy_api_key: keys.giphy,
        })
    }

    /// Asks Klipy. If there is no key, or no answer, nothing was found.
    ///
    /// # Errors
    ///
    /// Refuses a search without a word with `validation_failed`, and too many with
    /// `rate_limited`.
    pub async fn find_gifs(&self, user_id: UserId, question: GifQuestion) -> Result<GifPage> {
        self.gif_searches.take(user_id)?;
        let Some(key) = self.gif_keys().await?.klipy else {
            return Ok(GifPage::default());
        };
        let words = question.words.as_deref().map(str::trim);
        if words == Some("") {
            return Err(ErrorCode::ValidationFailed.into());
        }

        let count = question.count.unwrap_or(DEFAULT_COUNT).clamp(1, MAX_COUNT);
        let page = question.page.unwrap_or(1).max(1);
        let Some(url) = address(&self.settings.gif_service, &key, words, count, page) else {
            return Ok(GifPage::default());
        };
        Ok(timeout(PATIENCE, self.ask_klipy(&url))
            .await
            .ok()
            .flatten()
            .unwrap_or_default())
    }

    async fn ask_klipy(&self, url: &Url) -> Option<GifPage> {
        let wish = Wish {
            accept: Some("application/json"),
            ..Wish::default()
        };
        // The address has the key in it, which is why no error is logged with it.
        let answer = self.outbound.get(url.as_str(), wish).await.ok();
        let Some(answer) = answer.filter(|answer| {
            let is_success = answer.is_success();
            if !is_success {
                tracing::warn!(status = answer.status(), "the search for GIFs was refused");
            }
            is_success
        }) else {
            tracing::warn!("the search for GIFs has no answer");
            return None;
        };

        let body = answer.body(MAX_ANSWER).await?;
        let answer: KlipyAnswer = serde_json::from_slice(&body)
            .inspect_err(|error| tracing::warn!(%error, "the search for GIFs answers oddly"))
            .ok()?;
        Some(answer.into_page())
    }

    async fn gif_keys(&self) -> Result<Keys> {
        self.store
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT nullif(gif_api_key, ''), nullif(giphy_api_key, '') FROM instance_settings",
                        [],
                        |row| {
                            Ok(Keys {
                                klipy: row.get(0)?,
                                giphy: row.get(1)?,
                            })
                        },
                    )
                    .map_err(Failure::from)
            })
            .await
    }
}

fn address(service: &str, key: &str, words: Option<&str>, count: u32, page: u32) -> Option<Url> {
    let mut url = Url::parse(service).ok()?;
    url.path_segments_mut().ok()?.extend([
        key,
        "gifs",
        if words.is_some() {
            "search"
        } else {
            "trending"
        },
    ]);

    let mut query = url.query_pairs_mut();
    if let Some(words) = words {
        query.append_pair("q", words);
    }
    query.append_pair("per_page", &count.to_string());
    query.append_pair("page", &page.to_string());
    drop(query);
    Some(url)
}

#[derive(Deserialize)]
struct KlipyAnswer {
    #[serde(default)]
    result: bool,
    data: Option<KlipyPage>,
}

#[derive(Deserialize)]
struct KlipyPage {
    data: Vec<KlipyGif>,
    #[serde(default)]
    current_page: u32,
    #[serde(default)]
    has_next: bool,
}

#[derive(Deserialize)]
struct KlipyGif {
    id: serde_json::Value,
    slug: Option<String>,
    title: Option<String>,
    #[serde(default)]
    file: KlipySizes,
}

#[derive(Default, Deserialize)]
struct KlipySizes {
    hd: Option<KlipyKinds>,
    md: Option<KlipyKinds>,
    sm: Option<KlipyKinds>,
    xs: Option<KlipyKinds>,
}

#[derive(Deserialize)]
struct KlipyKinds {
    gif: Option<KlipyFile>,
    webp: Option<KlipyFile>,
}

#[derive(Deserialize)]
struct KlipyFile {
    url: String,
    #[serde(default)]
    width: i64,
    #[serde(default)]
    height: i64,
}

impl KlipyAnswer {
    fn into_page(self) -> GifPage {
        let Some(page) = self.data.filter(|_| self.result) else {
            return GifPage::default();
        };

        GifPage {
            results: page.data.into_iter().filter_map(KlipyGif::view).collect(),
            next: if page.has_next {
                page.current_page.saturating_add(1).to_string()
            } else {
                String::new()
            },
        }
    }
}

impl KlipyGif {
    /// Small and light for the list, large and exact for the message.
    fn view(self) -> Option<Gif> {
        let small = self.file.sm.or(self.file.xs)?;
        let small = small.webp.or(small.gif)?;
        let large = self.file.hd.or(self.file.md)?;
        let large = large.gif.or(large.webp)?;

        Some(Gif {
            id: self
                .slug
                .filter(|slug| !slug.is_empty())
                .unwrap_or_else(|| self.id.to_string()),
            title: self.title.unwrap_or_default(),
            preview_url: small.url,
            url: large.url,
            width: small.width,
            height: small.height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_and_words_cannot_change_the_address() {
        let url = address(
            "https://gifs.example.com/v1",
            "a/../b",
            Some("cats & dogs"),
            5,
            2,
        );

        assert_eq!(
            url.unwrap().as_str(),
            "https://gifs.example.com/v1/a%2F..%2Fb/gifs/search?q=cats+%26+dogs&per_page=5&page=2"
        );
    }
}
