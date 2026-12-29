//! Which version an instance runs, and whether there is a newer one.

use serde::{Deserialize, Serialize};

/// `GET /admin/instance/update-status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct UpdateStatus {
    pub current: Build,
    pub latest: Option<Release>,
    pub state: UpdateState,
    /// When GitHub was asked, if it was.
    pub checked_at: Option<i64>,
    pub check_enabled: bool,
    /// Why `latest` is empty.
    pub reason: Option<Unknown>,
    pub channel: Channel,
}

/// What runs here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Build {
    pub version: String,
    pub commit: Option<String>,
}

/// How what runs compares to the newest release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateState {
    /// It is the newest, or newer.
    UpToDate,
    /// There is a newer one.
    UpdateAvailable,
    /// Nobody can say.
    Unknown,
}

/// Why the newest release is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unknown {
    /// The operator does not want to ask.
    Disabled,
    /// There was no answer.
    Unreachable,
    /// GitHub was asked too often from here.
    RateLimited,
    /// The answer is not a release.
    Unparseable,
}

/// A release somebody can update to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// Its version.
    pub version: String,
    /// The page about it.
    pub url: String,
    /// When it was published, as GitHub writes it, or nothing.
    pub published_at: String,
}

/// How the instance was installed, which decides how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// From an image somebody else built.
    Prebuilt,
    /// From its source.
    Source,
    /// Nobody wrote it down.
    Unknown,
}
