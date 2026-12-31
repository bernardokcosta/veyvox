//! What admins decide about the instance as a whole.

use serde::{Deserialize, Serialize};

use crate::Patch;

/// When to clean up, and how much.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupSettings {
    /// Whether to do it at all.
    #[serde(rename = "diskCleanupEnabled")]
    pub enabled: bool,
    /// How full the disk is when it starts, in percent.
    #[serde(rename = "diskCleanupThresholdPercent")]
    pub threshold: i64,
    /// How full it may be afterwards.
    #[serde(rename = "diskCleanupTargetPercent")]
    pub target: i64,
    /// Days a file in a conversation is safe.
    #[serde(rename = "diskCleanupMinAgeDays")]
    pub min_age_days: i64,
}

/// `GET /settings/instance`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InstanceSettings {
    pub instance_name: String,
    pub registration_open: bool,
    pub space_creation_open: bool,
    /// The end of the key. All of it never leaves the server this way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gif_api_key: Option<String>,
    pub gif_enabled: bool,
    /// The end of the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub giphy_api_key: Option<String>,
    pub giphy_enabled: bool,
    pub max_upload_size_mb: i64,
    pub max_sticker_size_mb: i64,
    #[serde(flatten)]
    pub disk_cleanup: CleanupSettings,
    /// What the server asks of people besides the terms of Veyvox.
    #[serde(default)]
    pub terms_of_use: Option<String>,
    #[serde(default)]
    pub privacy_policy: Option<String>,
    /// Whether newer versions are installed without anybody asking.
    #[serde(default)]
    pub auto_update: bool,
}

/// `PATCH /settings/instance`. What is left out stays.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeInstance {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registration_open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_creation_open: Option<bool>,
    /// An empty one takes the key away. One as it is shown changes nothing.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub gif_api_key: Patch<String>,
    /// The same.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub giphy_api_key: Patch<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_upload_size_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_sticker_size_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_cleanup_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_cleanup_threshold_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_cleanup_target_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_cleanup_min_age_days: Option<f64>,
    /// An empty one takes them away.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub terms_of_use: Patch<String>,
    /// The same.
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub privacy_policy: Patch<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
}
