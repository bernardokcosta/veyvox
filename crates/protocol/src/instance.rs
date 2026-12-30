use serde::{Deserialize, Serialize};

/// The number of what this crate describes.
///
/// It grows when a client has to do something differently, not with every new field or
/// event: those are ignored by whoever does not know them.
pub const PROTOCOL: u32 = 1;

/// `GET /instance/info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    /// What it is called.
    pub name: String,
    /// The version that runs.
    pub version: String,
    /// Its [`PROTOCOL`], or 0 for a server from before there was one.
    #[serde(default)]
    pub protocol: u32,
    /// The commit it was built from, if that is known.
    pub commit: Option<String>,
    /// Where its source is, which its licence asks for.
    pub source_code_url: String,
    /// Whether anybody can sign up.
    pub registration_open: bool,
    /// Whether everybody can create spaces.
    pub space_creation_open: bool,
    /// The largest sticker.
    pub max_sticker_size_mb: i64,
    /// The revision of the terms that it has besides those of Veyvox, or 0 if it has none.
    /// Servers from before there were any do not say it.
    #[serde(default)]
    pub terms_revision: u32,
}
