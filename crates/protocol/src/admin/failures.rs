use serde::{Deserialize, Serialize};

/// What went wrong. Only fixed words and numbers, never what somebody wrote or who they
/// are: see `docs/systems/diagnostics.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct FailureKind {
    /// `client` or `server`: who says so.
    pub source: String,
    pub event: String,
    pub subsystem: String,
    pub level: String,
    /// Of the client.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// What the client runs on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directive: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// Places in the source code.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
}

/// The same thing that went wrong, however often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownFailure {
    /// What it is.
    #[serde(flatten)]
    pub kind: FailureKind,
    /// How often it was.
    pub count: u64,
    /// When it was first, of what was looked at.
    pub first_at: i64,
    /// When it was last.
    pub last_at: i64,
}

/// `GET /admin/diagnostics/failures`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownFailures {
    /// Errors first, and the latest first among them.
    pub failures: Vec<KnownFailure>,
}
