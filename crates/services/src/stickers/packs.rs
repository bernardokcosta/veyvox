//! Packs of stickers, as far as they are the same whoever they are for.
//!
//! A pack has versions, and each version its own items. What people see is the current
//! one. A pack of the store can have another that is being worked on or reviewed.

use veyvox_domain::{
    ids::{SpaceId, UserId},
    stickers::{PackId, PackItemId, PackStatus, Scope, VersionId},
};
use veyvox_protocol::{
    ErrorCode,
    stickers::{PackItem, Review},
};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Params, Row},
};

use super::token::{token, url};
use crate::{App, AssetId, Failure, Refusal, Result, clock};

/// What an admin said about it.
fn read_review(row: &Row<'_>) -> rusqlite::Result<Review> {
    Ok(Review {
        notes: row.get("review_notes")?,
        reviewed_by: row.get("reviewed_by")?,
        reviewed_at: row.get("reviewed_at")?,
    })
}

/// A pack as it is stored.
#[derive(Debug, Clone)]
pub(super) struct Pack {
    pub(super) id: PackId,
    pub(super) scope: Scope,
    pub(super) space_id: Option<SpaceId>,
    pub(super) name: String,
    pub(super) description: Option<String>,
    pub(super) creator_id: Option<UserId>,
    pub(super) creator_name: Option<String>,
    pub(super) cover: Option<AssetId>,
    pub(super) current_version: i64,
    pub(super) status: PackStatus,
    pub(super) review: Review,
    pub(super) created_at: i64,
    pub(super) updated_at: i64,
}

impl Pack {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            scope: row.get("scope_type")?,
            space_id: row.get("space_id")?,
            name: row.get("name")?,
            description: row.get("description")?,
            creator_id: row.get("creator_id")?,
            creator_name: row.get("creator_name")?,
            cover: row.get("cover_asset_id")?,
            current_version: row.get("current_version")?,
            status: row.get("status")?,
            review: read_review(row)?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }

    /// The pack that has this id, unless it is gone.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`.
    pub(super) fn find(connection: &Connection, id: &PackId) -> Result<Self> {
        Self::list(connection, "WHERE id = ?1 AND status <> 'deleted'", [id])?
            .pop()
            .ok_or_else(|| ErrorCode::StickerPackNotFound.into())
    }

    /// The packs that `rest` of the question asks for.
    pub(super) fn list(
        connection: &Connection,
        rest: &str,
        values: impl Params,
    ) -> Result<Vec<Self>> {
        connection
            .prepare_cached(&format!("SELECT * FROM sticker_packs {rest}"))?
            .query_map(values, Self::read)?
            .map(|pack| pack.map_err(Failure::from))
            .collect()
    }

    /// Remembers that something about the pack changed.
    pub(super) fn touch(&self, write: &Write<'_>) -> Result<()> {
        write.execute(
            "UPDATE sticker_packs SET updated_at = ?2 WHERE id = ?1",
            (&self.id, clock::now()),
        )?;
        Ok(())
    }
}

/// A version of a pack as it is stored.
#[derive(Debug, Clone)]
pub(super) struct Version {
    pub(super) id: VersionId,
    pub(super) number: i64,
    pub(super) name: String,
    pub(super) description: Option<String>,
    pub(super) cover: Option<AssetId>,
    pub(super) status: PackStatus,
    pub(super) review: Review,
}

/// Which of the versions people do not see yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// It can be changed.
    Editable,
    /// It waits for an admin.
    Pending,
    /// It does, or it was refused.
    Submitted,
    /// Any of them.
    Unpublished,
}

impl Stage {
    const fn statuses(self) -> &'static str {
        match self {
            Self::Editable => "'draft', 'rejected'",
            Self::Pending => "'pending_review'",
            Self::Submitted => "'pending_review', 'rejected'",
            Self::Unpublished => "'draft', 'pending_review', 'rejected'",
        }
    }
}

impl Version {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            number: row.get("version")?,
            name: row.get("name")?,
            description: row.get("description")?,
            cover: row.get("cover_asset_id")?,
            status: row.get("status")?,
            review: read_review(row)?,
        })
    }

    /// The version people see.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found` if there is none.
    pub(super) fn current(connection: &Connection, pack: &Pack) -> Result<Self> {
        connection
            .prepare_cached(
                "SELECT * FROM sticker_pack_versions WHERE pack_id = ?1 AND version = ?2",
            )?
            .query_row((&pack.id, pack.current_version), Self::read)
            .optional()?
            .ok_or_else(|| ErrorCode::StickerPackNotFound.into())
    }

    /// The newest version at a stage.
    pub(super) fn at(connection: &Connection, pack: &PackId, stage: Stage) -> Result<Option<Self>> {
        let version = connection
            .prepare_cached(&format!(
                "SELECT * FROM sticker_pack_versions WHERE pack_id = ?1 AND status IN ({}) \
                 ORDER BY version DESC LIMIT 1",
                stage.statuses()
            ))?
            .query_row([pack], Self::read)
            .optional()?;
        Ok(version)
    }

    /// How many stickers it has.
    pub(super) fn count(&self, connection: &Connection) -> Result<i64> {
        let count = connection
            .prepare_cached(
                "SELECT count(*) FROM sticker_pack_items WHERE version_id = ?1 AND status = 'active'",
            )?
            .query_row([&self.id], |row| row.get(0))?;
        Ok(count)
    }
}

/// What a new pack starts with.
pub(super) struct NewRow<'a> {
    pub(super) scope: Scope,
    pub(super) space_id: Option<SpaceId>,
    pub(super) name: &'a str,
    pub(super) description: Option<&'a str>,
    pub(super) cover: Option<&'a AssetId>,
    pub(super) creator_id: UserId,
}

impl App {
    /// Creates a pack with its first version, empty.
    pub(super) fn insert_pack(&self, write: &Write<'_>, new: &NewRow<'_>) -> Result<Pack> {
        let id = PackId::new(rand::random());
        let now = clock::now();
        let creator = self
            .facts
            .account(new.creator_id)
            .map(|account| account.username.clone());
        let (status, version_status) = match new.scope {
            Scope::Store => (PackStatus::Draft, PackStatus::Draft),
            Scope::User | Scope::Space => (PackStatus::Active, PackStatus::Approved),
        };

        write.execute(
            "INSERT INTO sticker_packs (id, scope_type, space_id, name, description, creator_id, creator_name, \
                                        cover_asset_id, status, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            (
                &id,
                new.scope,
                new.space_id,
                new.name,
                new.description,
                new.creator_id,
                creator,
                new.cover,
                status,
                now,
            ),
        )?;
        write.execute(
            "INSERT INTO sticker_pack_versions (id, pack_id, version, name, description, cover_asset_id, status, created_at) \
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7)",
            (
                VersionId::new(rand::random()),
                &id,
                new.name,
                new.description,
                new.cover,
                version_status,
                now,
            ),
        )?;
        Pack::find(write, &id)
    }

    /// Adds a sticker at the end of a version. The first one is on the cover.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_limit_exceeded`.
    pub(super) fn insert_item(
        &self,
        write: &Write<'_>,
        pack: &Pack,
        version: &Version,
        asset_id: AssetId,
        name: String,
    ) -> Result<PackItem> {
        check_room(write, pack, version)?;
        let sort_order = write.query_row(
            "SELECT coalesce(max(sort_order) + 1, 0) FROM sticker_pack_items \
             WHERE version_id = ?1 AND status = 'active'",
            [&version.id],
            |row| row.get(0),
        )?;
        let item = PackItem {
            id: PackItemId::new(rand::random()),
            pack_id: pack.id.clone(),
            version_id: version.id.clone(),
            token: token(&self.settings.public_origin, &asset_id),
            asset_id,
            name,
            sort_order,
            status: PackStatus::Active,
            created_at: clock::now(),
        };

        write.execute(
            "INSERT INTO sticker_pack_items (id, pack_id, version_id, asset_id, name, sort_order, status, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (
                &item.id,
                &item.pack_id,
                &item.version_id,
                &item.asset_id,
                &item.name,
                item.sort_order,
                item.status,
                item.created_at,
            ),
        )?;
        if version.cover.is_none() {
            write.execute(
                "UPDATE sticker_pack_versions SET cover_asset_id = ?2 WHERE id = ?1",
                (&version.id, &item.asset_id),
            )?;
            // What people see of a pack in the store changes only with a review.
            if pack.status != PackStatus::Approved {
                write.execute(
                    "UPDATE sticker_packs SET cover_asset_id = ?2 WHERE id = ?1",
                    (&pack.id, &item.asset_id),
                )?;
            }
        }
        Ok(item)
    }

    /// The stickers of a version in their order.
    pub(super) fn items(
        &self,
        connection: &Connection,
        version: &Version,
    ) -> Result<Vec<PackItem>> {
        connection
            .prepare_cached(
                "SELECT * FROM sticker_pack_items WHERE version_id = ?1 AND status = 'active' \
                 ORDER BY sort_order, created_at, id",
            )?
            .query_map([&version.id], |row| self.read_item(row))?
            .map(|item| item.map_err(Failure::from))
            .collect()
    }

    /// A sticker of a pack, whichever version it is in.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_not_found`.
    pub(super) fn item(
        &self,
        connection: &Connection,
        pack: &Pack,
        id: &PackItemId,
    ) -> Result<PackItem> {
        connection
            .prepare_cached(
                "SELECT * FROM sticker_pack_items WHERE id = ?1 AND pack_id = ?2 AND status = 'active'",
            )?
            .query_row((id, &pack.id), |row| self.read_item(row))
            .optional()?
            .ok_or_else(|| ErrorCode::StickerNotFound.into())
    }

    fn read_item(&self, row: &Row<'_>) -> rusqlite::Result<PackItem> {
        let asset_id = row.get("asset_id")?;
        Ok(PackItem {
            id: row.get("id")?,
            pack_id: row.get("pack_id")?,
            version_id: row.get("version_id")?,
            token: token(&self.settings.public_origin, &asset_id),
            asset_id,
            name: row.get("name")?,
            sort_order: row.get("sort_order")?,
            status: row.get("status")?,
            created_at: row.get("created_at")?,
        })
    }

    /// Where the picture on the cover is.
    pub(super) fn cover_url(&self, cover: Option<&AssetId>) -> Option<String> {
        cover.map(|cover| url(&self.settings.public_origin, cover))
    }
}

/// Whether one more sticker fits.
///
/// # Errors
///
/// Refuses with `sticker_pack_limit_exceeded`.
pub(super) fn check_room(connection: &Connection, pack: &Pack, version: &Version) -> Result<()> {
    let most = pack.scope.max_items();
    if version.count(connection)? >= most {
        return Err(Refusal::new(ErrorCode::StickerPackLimitExceeded)
            .with("max", most)
            .into());
    }
    Ok(())
}
