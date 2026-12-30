//! Pictures of stickers and games that nothing uses.

use std::collections::HashSet;

use veyvox_protocol::admin::Cleanup;
use veyvox_store::rusqlite::{self, Connection};

use super::{DAY_MS, GRACE_MS, Tally as _, blocking, scan, unreadable};
use crate::{App, AssetId, Failure, Result, assets::Assets, clock, stickers};

/// How long an unused picture stays. Whoever uploaded it uses it a moment later.
const UNUSED_MS: i64 = DAY_MS;
/// How long an icon belongs to whoever brought it. Their client brings it again when
/// they play.
const ICON_MS: i64 = 365 * DAY_MS;

const UNUSED_STICKERS: &str = "\
    SELECT id FROM sticker_assets WHERE created_at < ?1 AND id NOT IN ( \
        SELECT sticker_id FROM personal_stickers \
        UNION ALL SELECT asset_id FROM sticker_pack_items \
        UNION ALL SELECT cover_asset_id FROM sticker_packs WHERE cover_asset_id IS NOT NULL \
        UNION ALL SELECT cover_asset_id FROM sticker_pack_versions WHERE cover_asset_id IS NOT NULL)";
/// Whatever was said with a sticker.
const SAID: &str = "\
    SELECT content FROM messages WHERE content GLOB 'sticker:*' \
    UNION ALL SELECT content FROM message_bookmarks WHERE content GLOB 'sticker:*' \
    UNION ALL SELECT emoji FROM reactions WHERE emoji GLOB 'sticker:*'";
const UNUSED_ICONS: &str = "\
    SELECT id FROM game_icon_assets WHERE created_at < ?1 AND NOT EXISTS ( \
        SELECT 1 FROM game_icons WHERE icon_id = game_icon_assets.id AND created_at >= ?2)";

type Find = fn(&Connection) -> rusqlite::Result<HashSet<AssetId>>;

impl App {
    pub(super) async fn clean_stickers(&self, dry_run: bool) -> Result<Cleanup> {
        self.clean_assets(&self.stickers, unused_stickers, dry_run)
            .await
    }

    pub(super) async fn clean_game_icons(&self, dry_run: bool) -> Result<Cleanup> {
        if !dry_run {
            self.store
                .write(|write| {
                    write.execute(
                        "DELETE FROM game_icons WHERE created_at < ?1",
                        [clock::now() - ICON_MS],
                    )?;
                    Ok::<_, Failure>(())
                })
                .await?;
        }
        self.clean_assets(&self.game_icons, unused_icons, dry_run)
            .await
    }

    /// Forgets the pictures that `find` finds, and then deletes every file without a
    /// row, which is also what an upload leaves that broke off.
    async fn clean_assets(&self, assets: &Assets, find: Find, dry_run: bool) -> Result<Cleanup> {
        // Nobody adds one between its row and its file.
        let _turn = assets.turn.write().await;
        let table = assets.table;

        if !dry_run {
            // Mostly there are none, and looking for them must not hold up changes.
            let is_any = self
                .store
                .read(move |connection| Ok::<_, Failure>(!find(connection)?.is_empty()))
                .await?;
            if is_any {
                self.store
                    .write(move |write| {
                        for id in find(write)? {
                            write.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
                        }
                        Ok::<_, Failure>(())
                    })
                    .await?;
            }
        }

        let known: HashSet<AssetId> = self
            .store
            .read(move |connection| {
                let unused = find(connection)?;
                let mut known: HashSet<AssetId> = connection
                    .prepare(&format!("SELECT id FROM {table}"))?
                    .query_map([], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                known.retain(|id| !unused.contains(id));
                Ok::<_, Failure>(known)
            })
            .await?;
        let directory = assets.directory.clone();
        blocking(move || {
            let before = clock::now() - GRACE_MS;
            let mut cleanup = Cleanup::new(dry_run);
            for file in scan::files_in(&directory)? {
                let is_known = id_in(&file.filename).is_some_and(|id| known.contains(&id));
                if !is_known && file.modified_at < before {
                    cleanup.remove(&directory, &file);
                }
            }
            Ok(cleanup)
        })
        .await?
        .map_err(unreadable)
    }
}

/// Which picture a file is of.
fn id_in(name: &str) -> Option<AssetId> {
    let stem = name.strip_suffix(".webp")?;
    stem.strip_suffix("_preview").unwrap_or(stem).parse().ok()
}

fn unused_stickers(connection: &Connection) -> rusqlite::Result<HashSet<AssetId>> {
    let mut unused: HashSet<AssetId> = connection
        .prepare_cached(UNUSED_STICKERS)?
        .query_map([clock::now() - UNUSED_MS], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    if unused.is_empty() {
        return Ok(unused);
    }

    let mut said = connection.prepare_cached(SAID)?;
    let mut rows = said.query([])?;
    while let Some(row) = rows.next()? {
        if let Some(id) = stickers::asset_in(row.get_ref(0)?.as_str()?) {
            unused.remove(&id);
        }
    }
    Ok(unused)
}

fn unused_icons(connection: &Connection) -> rusqlite::Result<HashSet<AssetId>> {
    let now = clock::now();
    connection
        .prepare_cached(UNUSED_ICONS)?
        .query_map((now - UNUSED_MS, now - ICON_MS), |row| row.get(0))?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_and_its_small_version_are_of_the_same_id() {
        let id = "ab".repeat(32);

        for name in [format!("{id}.webp"), format!("{id}_preview.webp")] {
            assert_eq!(id_in(&name).unwrap().as_str(), id);
        }
        for name in [format!("{id}.0f.tmp"), id, "a.webp".to_owned()] {
            assert_eq!(id_in(&name), None, "{name}");
        }
    }
}
