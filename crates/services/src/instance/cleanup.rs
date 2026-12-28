//! What admins decide about a disk that fills up. Making room on it is elsewhere.

use serde::Serialize;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{Connection, params};

use super::{ChangeInstance, numbers::whole};
use crate::{Refusal, Result};

const THRESHOLDS: std::ops::RangeInclusive<i64> = 50..=99;
const MIN_TARGET: i64 = 10;
/// How far below the threshold a sweep has to get, so that the next upload does not
/// start another.
const MIN_GAP: i64 = 5;
const AGES: std::ops::RangeInclusive<i64> = 1..=3650;

/// When to clean up, and how much.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

impl CleanupSettings {
    pub(super) fn load(connection: &Connection) -> veyvox_store::rusqlite::Result<Self> {
        connection.query_row(
            "SELECT disk_cleanup_enabled, disk_cleanup_threshold_percent, disk_cleanup_target_percent, \
                    disk_cleanup_min_age_days FROM instance_settings",
            [],
            |row| {
                Ok(Self {
                    enabled: row.get(0)?,
                    threshold: row.get(1)?,
                    target: row.get(2)?,
                    min_age_days: row.get(3)?,
                })
            },
        )
    }

    pub(super) fn save(&self, connection: &Connection) -> Result<()> {
        connection.execute(
            "UPDATE instance_settings SET disk_cleanup_enabled = ?1, disk_cleanup_threshold_percent = ?2, \
             disk_cleanup_target_percent = ?3, disk_cleanup_min_age_days = ?4",
            params![self.enabled, self.threshold, self.target, self.min_age_days],
        )?;
        Ok(())
    }

    /// The settings after a change. Threshold and target are checked together, because
    /// neither means anything alone.
    pub(super) fn changed(self, change: &ChangeInstance) -> Result<Self, Refusal> {
        let threshold = match change.disk_cleanup_threshold_percent {
            Some(value) => whole(value, THRESHOLDS, ErrorCode::DiskCleanupThresholdOutOfRange)?,
            None => self.threshold,
        };
        let is_changed = change.disk_cleanup_threshold_percent.is_some()
            || change.disk_cleanup_target_percent.is_some();
        let target = if is_changed {
            #[expect(clippy::cast_precision_loss, reason = "a percentage")]
            let old = self.target as f64;
            whole(
                change.disk_cleanup_target_percent.unwrap_or(old),
                MIN_TARGET..=threshold - MIN_GAP,
                ErrorCode::DiskCleanupTargetOutOfRange,
            )?
        } else {
            self.target
        };

        Ok(Self {
            enabled: change.disk_cleanup_enabled.unwrap_or(self.enabled),
            threshold,
            target,
            min_age_days: match change.disk_cleanup_min_age_days {
                Some(value) => whole(value, AGES, ErrorCode::DiskCleanupAgeOutOfRange)?,
                None => self.min_age_days,
            },
        })
    }
}
