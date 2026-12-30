//! What the files of an instance take up, and what was done about it.

use serde::{Deserialize, Serialize};

/// What is in the directory of uploads, in numbers and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct StorageStats {
    pub total_files: u64,
    pub total_size: u64,
    pub referenced_files: u64,
    pub referenced_size: u64,
    /// Files nothing shows.
    pub orphaned_files: u64,
    pub orphaned_size: u64,
    /// Files somebody uploaded and never sent.
    pub unlinked_attachments: u64,
    pub unlinked_size: u64,
    /// Attachments whose message is gone. The database does not let that happen any
    /// more, so there are none.
    pub dangling_attachments: u64,
    pub dangling_size: u64,
    /// Uploads that stopped before they were whole.
    pub stale_tus_sessions: u64,
    pub stale_tus_size: u64,
    /// The largest kind first.
    pub breakdown: Vec<StorageKind>,
}

/// A kind of file, by the end of its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum FileKind {
    Audio,
    Document,
    Image,
    Other,
    Video,
}

/// How many files there are of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageKind {
    /// Which kind.
    #[serde(rename = "type")]
    pub kind: FileKind,
    /// How many.
    pub count: u64,
    /// How large they are together.
    pub size: u64,
}

/// What a cleanup did, or would do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleanup {
    /// Whether nothing was deleted, only counted.
    pub dry_run: bool,
    /// How many files.
    pub deleted_files: u64,
    /// How large they were together.
    pub freed_bytes: u64,
    /// How many attachments the database does not know any more.
    pub deleted_attachment_records: u64,
    /// The first of what went wrong.
    pub errors: Vec<String>,
}

/// What the owner decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskCleanup {
    /// Whether anything happens by itself.
    pub enabled: bool,
    /// How full the disk is when it starts, in percent.
    pub threshold_percent: u32,
    /// How full the disk is when it stops.
    pub target_percent: u32,
    /// How many days files of messages stay in any case.
    pub min_age_days: u32,
}

/// How far a run had to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiskStage {
    /// What nobody can see was enough.
    Safe,
    /// Files of messages went too.
    Media,
}

/// What was done about a disk that was nearly full.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct DiskRun {
    pub at: i64,
    pub used_percent_before: f64,
    pub used_percent_after: f64,
    pub stage: DiskStage,
    pub deleted_files: u64,
    pub freed_bytes: u64,
    pub errors: Vec<String>,
}

/// How full the disk is, and what is done about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct DiskStatus {
    #[serde(flatten)]
    pub settings: DiskCleanup,
    /// `None` like the others if the disk does not say.
    pub used_percent: Option<f64>,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub check_interval_minutes: u32,
    /// The last time something had to be done since the program started.
    pub last_run: Option<DiskRun>,
}
