//! Old files of messages, for whoever has no more room for them.

use std::{collections::BTreeSet, path::PathBuf};

use veyvox_domain::ids::ItemId;
use veyvox_protocol::admin::Cleanup;
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension},
};

use super::{DAY_MS, Tally as _, blocking, disk::Goal, scan::StoredFile};
use crate::{
    App, Failure, Result, clock,
    files::{self, is_safe_name, name_of, thumbnail_name},
};

/// How many files go before other changes get their turn, and before the next look at
/// whether there is room again.
const AT_ONCE: usize = 20;

impl App {
    /// Deletes the files of messages older than `days`. The messages stay, and so does
    /// a file that something else shows, like a profile.
    ///
    /// # Errors
    ///
    /// Fails if the database does. A file that cannot be deleted is noted in the
    /// answer instead.
    pub async fn clean_old_media(&self, days: u32, dry_run: bool) -> Result<Cleanup> {
        let _turn = self.storage.turn.lock().await;
        self.clean_media(days, usize::MAX, dry_run, None).await
    }

    /// Deletes the files of messages older than `days`, the oldest first, until the disk
    /// is as empty as the goal says or there were `most`.
    pub(super) async fn clean_media(
        &self,
        days: u32,
        most: usize,
        dry_run: bool,
        goal: Option<Goal>,
    ) -> Result<Cleanup> {
        let before = clock::now() - i64::from(days) * DAY_MS;
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let old: Vec<ItemId> = self
            .store
            .read(move |connection| {
                connection
                    .prepare_cached(
                        "SELECT id FROM attachments WHERE message_id IS NOT NULL AND created_at < ?1 \
                         ORDER BY created_at, id LIMIT ?2",
                    )?
                    .query_map((before, most), |row| row.get(0))?
                    .collect::<Result<_, _>>()
                    .map_err(Failure::from)
            })
            .await?;

        let mut cleanup = Cleanup::new(dry_run);
        for some in old.chunks(AT_ONCE) {
            if let Some(goal) = &goal
                && goal.is_reached().await
            {
                break;
            }
            cleanup.add(self.clean_attachments(some.to_vec(), dry_run).await?);
        }
        Ok(cleanup)
    }

    async fn clean_attachments(&self, ids: Vec<ItemId>, dry_run: bool) -> Result<Cleanup> {
        let forgotten = if dry_run {
            self.store
                .read(move |connection| {
                    let old = removable(connection, &ids)?;
                    Ok::<_, Failure>(Forgotten {
                        records: old.len(),
                        files: old.iter().flat_map(|(_, name)| both(name)).collect(),
                    })
                })
                .await?
        } else {
            self.store
                .write(move |write| Ok::<_, Failure>(forget(write, &ids)?))
                .await?
        };

        let directory: PathBuf = self.files.directory().to_owned();
        blocking(move || {
            let mut cleanup = Cleanup::new(dry_run);
            cleanup.deleted_attachment_records =
                u64::try_from(forgotten.records).unwrap_or(u64::MAX);
            for name in forgotten.files {
                match StoredFile::find(&directory, name) {
                    Ok(Some(file)) => cleanup.remove(&directory, &file),
                    Ok(None) => {}
                    Err(error) => cleanup.fail(error.to_string()),
                }
            }
            cleanup
        })
        .await
    }
}

/// Attachments that are gone.
struct Forgotten {
    records: usize,
    /// Files nothing shows without them.
    files: BTreeSet<String>,
}

fn forget(write: &Write<'_>, ids: &[ItemId]) -> rusqlite::Result<Forgotten> {
    let old = removable(write, ids)?;
    for (id, _) in &old {
        write.execute("DELETE FROM attachments WHERE id = ?1", [id])?;
    }

    let mut files = BTreeSet::new();
    for name in old.iter().flat_map(|(_, name)| both(name)) {
        // Two messages can show the same file.
        if !files::is_referenced(write, &name)? {
            files.insert(name);
        }
    }
    Ok(Forgotten {
        records: old.len(),
        files,
    })
}

/// Those of the attachments that are still there and nobody's picture.
fn removable(connection: &Connection, ids: &[ItemId]) -> rusqlite::Result<Vec<(ItemId, String)>> {
    let mut find = connection.prepare_cached("SELECT filename FROM attachments WHERE id = ?1")?;
    let mut old = Vec::new();
    for id in ids {
        let name: Option<String> = find.query_row([id], |row| row.get(0)).optional()?;
        if let Some(name) = name
            && !files::is_picture(connection, &name)?
        {
            old.push((*id, name));
        }
    }
    Ok(old)
}

/// The names of a file and its small picture, unless they are no plain names.
fn both(name: &str) -> impl Iterator<Item = String> {
    let name = name_of(name).to_owned();
    [thumbnail_name(&name), name]
        .into_iter()
        .filter(|name| is_safe_name(name))
}
