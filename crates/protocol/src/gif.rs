//! Moving pictures that somebody can look for.

use serde::{Deserialize, Serialize};

/// Which searches there are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GifAvailability {
    /// Whether there is any.
    pub enabled: bool,
    /// Whether the server asks Klipy.
    pub klipy: bool,
    /// With this the client asks GIPHY itself, whose terms want it so.
    pub giphy_api_key: Option<String>,
}

/// Some of what was found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GifPage {
    /// The pictures.
    pub results: Vec<Gif>,
    /// How to ask for more, empty at the end.
    pub next: String,
}

/// A moving picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Gif {
    pub id: String,
    pub title: String,
    /// A small one, to choose from.
    pub preview_url: String,
    /// The one to send.
    pub url: String,
    /// Of the small one, or 0.
    pub width: i64,
    /// Of the small one, or 0.
    pub height: i64,
}
