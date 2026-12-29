//! What admins decide about a disk that fills up. Making room on it is elsewhere.

use veyvox_protocol::{
    ErrorCode,
    admin::{ChangeInstance, CleanupSettings},
};
use veyvox_store::rusqlite::{self, Connection, params};

use super::numbers::whole;
use crate::{Refusal, Result};

const THRESHOLDS: std::ops::RangeInclusive<i64> = 50..=99;
const MIN_TARGET: i64 = 10;
/// How far below the threshold a sweep has to get, so that the next upload does not
/// start another.
const MIN_GAP: i64 = 5;
const AGES: std::ops::RangeInclusive<i64> = 1..=3650;

pub(super) fn load(connection: &Connection) -> rusqlite::Result<CleanupSettings> {
    connection.query_row(
        "SELECT disk_cleanup_enabled, disk_cleanup_threshold_percent, disk_cleanup_target_percent, \
                disk_cleanup_min_age_days FROM instance_settings",
        [],
        |row| {
            Ok(CleanupSettings {
                enabled: row.get(0)?,
                threshold: row.get(1)?,
                target: row.get(2)?,
                min_age_days: row.get(3)?,
            })
        },
    )
}

pub(super) fn save(cleanup: CleanupSettings, connection: &Connection) -> Result<()> {
    connection.execute(
        "UPDATE instance_settings SET disk_cleanup_enabled = ?1, disk_cleanup_threshold_percent = ?2, \
         disk_cleanup_target_percent = ?3, disk_cleanup_min_age_days = ?4",
        params![cleanup.enabled, cleanup.threshold, cleanup.target, cleanup.min_age_days],
    )?;
    Ok(())
}

/// The settings after a change. Threshold and target are checked together, because
/// neither means anything alone.
pub(super) fn changed(
    old: CleanupSettings,
    change: &ChangeInstance,
) -> Result<CleanupSettings, Refusal> {
    let threshold = match change.disk_cleanup_threshold_percent {
        Some(value) => whole(value, THRESHOLDS, ErrorCode::DiskCleanupThresholdOutOfRange)?,
        None => old.threshold,
    };
    let is_changed = change.disk_cleanup_threshold_percent.is_some()
        || change.disk_cleanup_target_percent.is_some();
    let target = if is_changed {
        #[expect(clippy::cast_precision_loss, reason = "a percentage")]
        let old_target = old.target as f64;
        whole(
            change.disk_cleanup_target_percent.unwrap_or(old_target),
            MIN_TARGET..=threshold - MIN_GAP,
            ErrorCode::DiskCleanupTargetOutOfRange,
        )?
    } else {
        old.target
    };

    Ok(CleanupSettings {
        enabled: change.disk_cleanup_enabled.unwrap_or(old.enabled),
        threshold,
        target,
        min_age_days: match change.disk_cleanup_min_age_days {
            Some(value) => whole(value, AGES, ErrorCode::DiskCleanupAgeOutOfRange)?,
            None => old.min_age_days,
        },
    })
}
