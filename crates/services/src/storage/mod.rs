//! Room on the disk: how much there is, and what nobody sees any more.
//!
//! A file is only deleted after everything that could show it was looked at, in one
//! look at the database that began after the file was found. A file changed within the
//! last hour stays, whatever the database says: its row may be about to come.

mod disk;
mod media;
mod pictures;
mod scan;

use std::{cmp::Reverse, io, path::Path};

use serde::Serialize;
use tokio::{sync::Mutex, task};
use veyvox_store::rusqlite::{self, Connection};

pub use self::{
    disk::{CHECK_MINUTES, DiskCleanup, DiskRun, DiskStage, DiskStatus, DiskUsage},
    scan::StoredFile,
};
use crate::{App, Failure, Result, clock};

const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// How long a file stays that nothing shows, and an upload that nobody sent.
const GRACE_MS: i64 = HOUR_MS;
/// More than anybody reads; the log has all of them.
const MAX_ERRORS: usize = 20;

/// What the cleaning works with.
#[derive(Default)]
pub(crate) struct Storage {
    /// One cleanup at a time.
    turn: Mutex<()>,
    last_run: parking_lot::Mutex<Option<DiskRun>>,
}

/// What a cleanup did, or would do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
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

impl Cleanup {
    fn new(dry_run: bool) -> Self {
        Self {
            dry_run,
            ..Self::default()
        }
    }

    /// Deletes a file, or only counts it. One that is gone already does not count.
    fn remove(&mut self, directory: &Path, file: &StoredFile) {
        let removed = if self.dry_run {
            Ok(())
        } else {
            std::fs::remove_file(directory.join(&file.filename))
        };
        match removed {
            Ok(()) => {
                self.deleted_files += 1;
                self.freed_bytes += file.size;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, name = file.filename, "a file cannot be deleted");
                self.fail(format!("{}: {error}", file.filename));
            }
        }
    }

    fn fail(&mut self, error: String) {
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(error);
        }
    }

    fn add(&mut self, other: Self) {
        self.deleted_files += other.deleted_files;
        self.freed_bytes += other.freed_bytes;
        self.deleted_attachment_records += other.deleted_attachment_records;
        for error in other.errors {
            self.fail(error);
        }
    }
}

/// How many files there are of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StorageKind {
    /// Which kind: `image`, `video`, `audio`, `document` or `other`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// How many.
    pub count: u64,
    /// How large they are together.
    pub size: u64,
}

/// What is in the directory of uploads, in numbers and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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

impl App {
    /// What is in the directory of uploads.
    ///
    /// # Errors
    ///
    /// Fails if the directory or the database cannot be read.
    pub async fn storage_stats(&self) -> Result<StorageStats> {
        let files = self.stored_files().await?;
        let (count, size) = scan::sum(&files);
        let breakdown = scan::by_kind(&files);
        let (orphans, orphaned_size) = scan::sum(&self.unshown(files, false).await?);

        let stale_since = clock::now() - GRACE_MS;
        let stale = self.uploads.staging.list().await?.into_iter();
        let stale = stale.filter(|upload| upload.modified_at < stale_since);
        let (stale_tus_sessions, stale_tus_size) = stale.fold((0, 0), |(count, size), upload| {
            (count + 1, size + upload.size)
        });
        let (unlinked_attachments, unlinked_size) = self
            .store
            .read(|connection| Ok::<_, Failure>(loose(connection, clock::now() - GRACE_MS)?))
            .await?;

        Ok(StorageStats {
            total_files: count,
            total_size: size,
            referenced_files: count - orphans,
            referenced_size: size - orphaned_size,
            orphaned_files: orphans,
            orphaned_size,
            unlinked_attachments,
            unlinked_size,
            dangling_attachments: 0,
            dangling_size: 0,
            stale_tus_sessions,
            stale_tus_size,
            breakdown,
        })
    }

    /// The files nothing shows, the largest first.
    ///
    /// # Errors
    ///
    /// Fails if the directory or the database cannot be read.
    pub async fn orphaned_files(&self) -> Result<Vec<StoredFile>> {
        let files = self.stored_files().await?;
        let mut orphans = self.unshown(files, false).await?;
        orphans.sort_unstable_by_key(|file| Reverse(file.size));
        Ok(orphans)
    }

    /// Deletes what nobody can see: files nothing shows, uploads nobody sent, and
    /// unused pictures of stickers and games. With `dry_run` it only counts them.
    ///
    /// # Errors
    ///
    /// Fails if the directory or the database cannot be read. A file that cannot be
    /// deleted is noted in the answer instead.
    pub async fn clean_storage(&self, dry_run: bool) -> Result<Cleanup> {
        let _turn = self.storage.turn.lock().await;
        self.clean_unseen(dry_run).await
    }

    async fn clean_unseen(&self, dry_run: bool) -> Result<Cleanup> {
        let mut cleanup = Cleanup::new(dry_run);
        let before = clock::now() - GRACE_MS;

        // Files last: those of an upload nobody sent are not shown any more then.
        cleanup.deleted_attachment_records = if dry_run {
            self.store
                .read(move |connection| Ok::<_, Failure>(loose(connection, before)?.0))
                .await?
        } else {
            self.store
                .write(move |write| {
                    let deleted = write.execute(
                        "DELETE FROM attachments WHERE message_id IS NULL AND created_at < ?1",
                        [before],
                    )?;
                    Ok::<_, Failure>(u64::try_from(deleted).unwrap_or(u64::MAX))
                })
                .await?
        };
        let files = self.stored_files().await?;
        let files = self.unshown(files, true).await?;
        let directory = self.files.directory().to_owned();
        let mut cleanup = blocking(move || {
            for file in &files {
                cleanup.remove(&directory, file);
            }
            cleanup
        })
        .await?;

        cleanup.add(self.clean_stickers(dry_run).await?);
        cleanup.add(self.clean_game_icons(dry_run).await?);
        if !dry_run && cleanup.deleted_files > 0 {
            tracing::info!(
                files = cleanup.deleted_files,
                bytes = cleanup.freed_bytes,
                "files nobody sees are deleted"
            );
        }
        Ok(cleanup)
    }

    /// Deletes uploads that stopped at least `hours` ago before they were whole.
    ///
    /// # Errors
    ///
    /// Fails if their directory cannot be read.
    pub async fn clean_unfinished_uploads(&self, hours: u32, dry_run: bool) -> Result<Cleanup> {
        let _turn = self.storage.turn.lock().await;
        self.clean_unfinished(hours, dry_run).await
    }

    async fn clean_unfinished(&self, hours: u32, dry_run: bool) -> Result<Cleanup> {
        let before = clock::now() - i64::from(hours) * HOUR_MS;
        let mut cleanup = Cleanup::new(dry_run);
        for upload in self.uploads.staging.list().await? {
            if upload.modified_at >= before {
                continue;
            }
            if dry_run || self.remove_unfinished(&upload).await {
                cleanup.deleted_files += 1;
                cleanup.freed_bytes += upload.size;
            }
        }
        Ok(cleanup)
    }

    async fn stored_files(&self) -> Result<Vec<StoredFile>> {
        let directory = self.files.directory().to_owned();
        blocking(move || scan::files_in(&directory))
            .await?
            .map_err(unreadable)
    }

    /// Those of these files that nothing shows. `without_loose` also counts the ones
    /// somebody uploaded and never sent.
    async fn unshown(
        &self,
        files: Vec<StoredFile>,
        without_loose: bool,
    ) -> Result<Vec<StoredFile>> {
        let before = clock::now() - GRACE_MS;
        self.store
            .read(move |connection| {
                let loose_since = if without_loose { before } else { i64::MIN };
                Ok(scan::unshown(connection, files, before, loose_since)?)
            })
            .await
    }
}

/// How many attachments somebody uploaded before and never sent, and their size.
fn loose(connection: &Connection, before: i64) -> rusqlite::Result<(u64, u64)> {
    connection.query_row(
        "SELECT count(*), coalesce(sum(size), 0) FROM attachments WHERE message_id IS NULL AND created_at < ?1",
        [before],
        |row| {
            let (count, size): (i64, i64) = (row.get(0)?, row.get(1)?);
            Ok((count.unsigned_abs(), size.unsigned_abs()))
        },
    )
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    task::spawn_blocking(work)
        .await
        .map_err(|error| Failure::Broken(format!("a look at the files broke off: {error}")))
}

#[expect(clippy::needless_pass_by_value, reason = "map_err passes it so")]
fn unreadable(error: io::Error) -> Failure {
    Failure::Broken(format!("the files cannot be read: {error}"))
}
