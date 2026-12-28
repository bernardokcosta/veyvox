//! Making room when the disk is nearly full.
//!
//! First goes what nobody can see. Only if that is not enough go files of messages,
//! the oldest first and none that are newer than the owner says. All of it is off
//! until the owner turns it on, because it deletes what people sent.

use std::{path::Path, sync::Arc};

use serde::Serialize;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{self, Connection, OptionalExtension};

use super::{Cleanup, blocking};
use crate::{App, Failure, Result, clock};

/// How often to look at the disk, in minutes.
pub const CHECK_MINUTES: u32 = 15;
/// The most files of messages that go at once.
const MAX_MEDIA: usize = 20_000;
/// How old an unfinished upload is before it goes, in hours.
const UNFINISHED_HOURS: u32 = 1;
/// How far below the start the end is at least, so that it does not start again soon.
const DISTANCE: u32 = 5;

/// How full a disk is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskUsage {
    /// What this program could use if nothing were there.
    pub total_bytes: u64,
    /// What is taken.
    pub used_bytes: u64,
}

impl DiskUsage {
    /// How full the disk is that this directory is on, in the way of `df`.
    fn of(directory: &Path) -> Option<Self> {
        let disk = fs4::statvfs(directory).ok()?;
        let used_bytes = disk.total_space().checked_sub(disk.free_space())?;
        let total_bytes = used_bytes.checked_add(disk.available_space())?;
        (total_bytes > 0).then_some(Self {
            total_bytes,
            used_bytes,
        })
    }

    /// In tenths of a percent.
    fn tenths(self) -> u32 {
        let tenths = u128::from(self.used_bytes) * 1000 / u128::from(self.total_bytes.max(1));
        u32::try_from(tenths).unwrap_or(u32::MAX)
    }
}

/// In percent, to one digit.
fn percent(tenths: u32) -> f64 {
    f64::from(tenths) / 10.0
}

/// Says how full the disk is, as often as somebody asks.
#[derive(Clone)]
struct Meter(Arc<dyn Fn() -> Option<DiskUsage> + Send + Sync>);

impl Meter {
    /// In tenths of a percent, or `None` if the disk does not say.
    async fn read(&self) -> Option<u32> {
        let measure = self.0.clone();
        blocking(move || measure())
            .await
            .ok()?
            .map(DiskUsage::tenths)
    }
}

/// How empty the disk has to be.
pub(super) struct Goal {
    meter: Meter,
    /// In tenths of a percent.
    below: u32,
}

impl Goal {
    /// Whether the disk is that empty. One that does not say is not.
    pub(super) async fn is_reached(&self) -> bool {
        self.meter
            .read()
            .await
            .is_some_and(|used| used < self.below)
    }
}

/// What the owner decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

impl Default for DiskCleanup {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_percent: 90,
            target_percent: 80,
            min_age_days: 30,
        }
    }
}

impl DiskCleanup {
    /// What the owner decided, brought to what makes sense together.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub fn load(connection: &Connection) -> rusqlite::Result<Self> {
        let stored = connection
            .prepare_cached(
                "SELECT disk_cleanup_enabled, disk_cleanup_threshold_percent, \
                 disk_cleanup_target_percent, disk_cleanup_min_age_days FROM instance_settings",
            )?
            .query_row([], |row| {
                Ok(Self {
                    enabled: row.get(0)?,
                    threshold_percent: row.get(1)?,
                    target_percent: row.get(2)?,
                    min_age_days: row.get(3)?,
                })
            })
            .optional()?;
        Ok(stored.unwrap_or_default().sensible())
    }

    fn sensible(self) -> Self {
        let threshold_percent = self.threshold_percent.clamp(50, 99);
        Self {
            enabled: self.enabled,
            threshold_percent,
            target_percent: self.target_percent.clamp(10, threshold_percent - DISTANCE),
            min_age_days: self.min_age_days.max(1),
        }
    }
}

/// How far a run had to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiskStage {
    /// What nobody can see was enough.
    Safe,
    /// Files of messages went too.
    Media,
}

/// What was done about a disk that was nearly full.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize)]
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

impl App {
    /// How full the disk is, and what is done about it.
    ///
    /// # Errors
    ///
    /// Fails if the database cannot be read.
    pub async fn disk_status(&self) -> Result<DiskStatus> {
        let settings = self.disk_cleanup().await?;
        let usage = self.disk_usage().await;
        Ok(DiskStatus {
            settings,
            used_percent: usage.map(|usage| percent(usage.tenths())),
            total_bytes: usage.map(|usage| usage.total_bytes),
            used_bytes: usage.map(|usage| usage.used_bytes),
            check_interval_minutes: CHECK_MINUTES,
            last_run: self.storage.last_run.lock().clone(),
        })
    }

    /// Makes room now, if the disk is as full as the owner said. Returns `None` if it
    /// is not, or if somebody is cleaning up already.
    ///
    /// # Errors
    ///
    /// Refuses with `disk_cleanup_disabled` until the owner turns it on.
    pub async fn sweep_disk(&self) -> Result<Option<DiskRun>> {
        if !self.disk_cleanup().await?.enabled {
            return Err(ErrorCode::DiskCleanupDisabled.into());
        }
        self.relieve_disk().await
    }

    /// Like [`App::sweep_disk`], and does nothing as long as it is turned off.
    ///
    /// # Errors
    ///
    /// Fails if the files or the database cannot be read.
    pub async fn relieve_disk(&self) -> Result<Option<DiskRun>> {
        let data = self.settings.data.clone();
        self.relieve(move || DiskUsage::of(&data)).await
    }

    /// Like [`App::relieve_disk`], for a disk that is as full as `measure` says.
    ///
    /// # Errors
    ///
    /// Fails if the files or the database cannot be read.
    pub async fn relieve(
        &self,
        measure: impl Fn() -> Option<DiskUsage> + Send + Sync + 'static,
    ) -> Result<Option<DiskRun>> {
        let Ok(_turn) = self.storage.turn.try_lock() else {
            return Ok(None);
        };
        let settings = self.disk_cleanup().await?;
        if !settings.enabled {
            return Ok(None);
        }
        let (start, end) = (
            settings.threshold_percent * 10,
            settings.target_percent * 10,
        );
        let meter = Meter(Arc::new(measure));
        let Some(before) = meter.read().await else {
            return Ok(None);
        };
        if before < start {
            return Ok(None);
        }

        let mut cleanup = Cleanup::new(false);
        cleanup.add(self.clean_unseen(false).await?);
        cleanup.add(self.clean_unfinished(UNFINISHED_HOURS, false).await?);
        let mut stage = DiskStage::Safe;
        if meter.read().await.unwrap_or(before) >= start {
            stage = DiskStage::Media;
            let goal = Goal {
                meter: meter.clone(),
                below: end,
            };
            cleanup.add(
                self.clean_media(settings.min_age_days, MAX_MEDIA, false, Some(goal))
                    .await?,
            );
        }

        let run = DiskRun {
            at: clock::now(),
            used_percent_before: percent(before),
            used_percent_after: percent(meter.read().await.unwrap_or(before)),
            stage,
            deleted_files: cleanup.deleted_files,
            freed_bytes: cleanup.freed_bytes,
            errors: cleanup.errors,
        };
        tracing::info!(?run, "the disk was nearly full");
        *self.storage.last_run.lock() = Some(run.clone());
        Ok(Some(run))
    }

    async fn disk_cleanup(&self) -> Result<DiskCleanup> {
        self.store
            .read(|connection| Ok::<_, Failure>(DiskCleanup::load(connection)?))
            .await
    }

    async fn disk_usage(&self) -> Option<DiskUsage> {
        let directory = self.settings.data.clone();
        blocking(move || DiskUsage::of(&directory)).await.ok()?
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::fine((90, 80, 30), (90, 80, 30))]
    #[case::too_low((1, 1, 0), (50, 10, 1))]
    #[case::too_high((500, 500, 9), (99, 94, 9))]
    #[case::too_close((80, 79, 1), (80, 75, 1))]
    fn the_end_is_well_below_the_start(
        #[case] sent: (u32, u32, u32),
        #[case] expected: (u32, u32, u32),
    ) {
        let settings = DiskCleanup {
            enabled: true,
            threshold_percent: sent.0,
            target_percent: sent.1,
            min_age_days: sent.2,
        }
        .sensible();

        let is = (
            settings.threshold_percent,
            settings.target_percent,
            settings.min_age_days,
        );
        assert_eq!(is, expected);
    }

    #[test]
    fn the_disk_of_a_directory_can_be_measured() {
        let usage = DiskUsage::of(&std::env::temp_dir()).unwrap();

        assert!(usage.used_bytes > 0 && usage.used_bytes <= usage.total_bytes);
    }
}
