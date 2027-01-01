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
    /// Whether newer versions are installed without anybody asking.
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub updater: Updater,
}

/// The program on the machine of the server that installs updates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Updater {
    /// What it does.
    pub state: UpdaterState,
    /// The version it was asked for last.
    pub version: Option<String>,
    /// Why it failed, if it did.
    pub reason: Option<UpdateFailure>,
    /// Since when it is so.
    pub at: Option<i64>,
}

/// What the updater does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdaterState {
    /// There is none, so somebody has to update on the machine itself.
    #[default]
    Missing,
    /// It waits.
    Ready,
    /// It was asked and has not begun.
    Requested,
    /// It installs an update.
    Running,
    /// The last update worked.
    Done,
    /// The last update did not work.
    Failed,
}

/// Why an update did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateFailure {
    /// The updater did not begin.
    NoAnswer,
    /// The database could not be copied.
    Backup,
    /// The new version could not be had, or is not there yet.
    Download,
    /// The new version did not work, and the one from before is back.
    Unhealthy,
    /// The operator keeps the server on one version.
    Pinned,
    /// Something else, which its log says.
    #[serde(other)]
    Other,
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
