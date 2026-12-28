//! What admins do with the packs of others.

use serde::Deserialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{Connection, params};

use super::{
    PackId, PackStatus, Scope, StorePack,
    packs::{Pack, Stage, Version},
};
use crate::{App, Result, clock};

/// Which packs an admin wants to see.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PackFilter {
    /// Only those with this status.
    pub status: Option<String>,
    /// Only those with this in their name.
    pub q: Option<String>,
}

impl App {
    fn check_admin(&self, user_id: UserId) -> Result<()> {
        if self.facts.is_admin(user_id) {
            Ok(())
        } else {
            Err(ErrorCode::Forbidden.into())
        }
    }

    /// The packs that wait for an admin, as they would be.
    ///
    /// # Errors
    ///
    /// Refuses anybody but admins.
    pub async fn packs_to_review(&self, user_id: UserId) -> Result<Vec<StorePack>> {
        self.check_admin(user_id)?;
        let app = self.clone();
        self.store
            .read(move |connection| {
                let packs = Pack::list(
                    connection,
                    "WHERE scope_type = 'store' AND status IN ('pending_review', 'approved') \
                       AND id IN (SELECT pack_id FROM sticker_pack_versions WHERE status = 'pending_review') \
                     ORDER BY updated_at DESC, id",
                    [],
                )?;
                packs
                    .into_iter()
                    .map(|pack| {
                        let version = pending(connection, &pack)?;
                        let pack = Pack {
                            status: PackStatus::PendingReview,
                            ..pack
                        };
                        app.edited_pack(connection, pack, version)
                    })
                    .collect()
            })
            .await
    }

    /// Every pack there is, whoever it is for.
    ///
    /// # Errors
    ///
    /// Refuses anybody but admins.
    pub async fn all_packs(&self, user_id: UserId, filter: PackFilter) -> Result<Vec<StorePack>> {
        self.check_admin(user_id)?;
        let app = self.clone();
        let status = filter.status.filter(|status| !status.is_empty());
        let wanted = filter.q.unwrap_or_default().trim().to_lowercase();
        self.store
            .read(move |connection| {
                let packs = Pack::list(
                    connection,
                    "WHERE ?1 IS NULL OR status = ?1 ORDER BY updated_at DESC, id",
                    [status],
                )?;
                packs
                    .into_iter()
                    .filter(|pack| pack.name.to_lowercase().contains(&wanted))
                    .map(|pack| {
                        let version = Version::current(connection, &pack)?;
                        app.store_pack(connection, pack, &version)
                    })
                    .collect()
            })
            .await
    }

    /// Makes the version that waits the one everybody sees.
    ///
    /// # Errors
    ///
    /// Refuses anybody but admins, `sticker_pack_not_found`, and
    /// `sticker_pack_invalid_state` if none waits.
    pub async fn approve_pack(&self, user_id: UserId, id: PackId) -> Result<PackStatus> {
        self.check_admin(user_id)?;
        self.store
            .write(move |write| {
                let pack = reviewable(write, &id)?;
                let version = pending(write, &pack)?;
                let now = clock::now();

                write.execute(
                    "UPDATE sticker_pack_versions SET status = 'approved', review_notes = NULL, reviewed_by = ?2, \
                                                      reviewed_at = ?3 WHERE id = ?1",
                    (&version.id, user_id, now),
                )?;
                write.execute(
                    "UPDATE sticker_packs SET name = ?2, description = ?3, cover_asset_id = ?4, current_version = ?5, \
                                              status = 'approved', review_notes = NULL, reviewed_by = ?6, \
                                              reviewed_at = ?7, updated_at = ?7 WHERE id = ?1",
                    params![
                        pack.id,
                        version.name,
                        version.description,
                        version.cover,
                        version.number,
                        user_id,
                        now
                    ],
                )?;
                Ok(PackStatus::Approved)
            })
            .await
    }

    /// Sends the version that waits back to whoever made it. What everybody sees of
    /// the pack stays.
    ///
    /// # Errors
    ///
    /// Refuses anybody but admins, `sticker_pack_not_found`, and
    /// `sticker_pack_invalid_state` if none waits.
    pub async fn reject_pack(
        &self,
        user_id: UserId,
        id: PackId,
        notes: Option<String>,
    ) -> Result<PackStatus> {
        self.check_admin(user_id)?;
        let notes = notes
            .map(|notes| notes.trim().to_owned())
            .filter(|notes| !notes.is_empty());
        self.store
            .write(move |write| {
                let pack = reviewable(write, &id)?;
                let version = pending(write, &pack)?;
                let now = clock::now();

                write.execute(
                    "UPDATE sticker_pack_versions SET status = 'rejected', review_notes = ?2, reviewed_by = ?3, \
                                                      reviewed_at = ?4 WHERE id = ?1",
                    (&version.id, &notes, user_id, now),
                )?;
                pack.touch(write)?;
                if pack.status == PackStatus::Approved {
                    return Ok(PackStatus::Approved);
                }
                write.execute(
                    "UPDATE sticker_packs SET status = 'rejected', review_notes = ?2, reviewed_by = ?3, \
                                              reviewed_at = ?4 WHERE id = ?1",
                    (&pack.id, &notes, user_id, now),
                )?;
                Ok(PackStatus::Rejected)
            })
            .await
    }

    /// Takes a pack out of the store, or puts it back.
    ///
    /// # Errors
    ///
    /// Refuses anybody but admins, `sticker_pack_not_found`, and a status that comes
    /// only from a review with `validation_failed`.
    pub async fn set_pack_status(
        &self,
        user_id: UserId,
        id: PackId,
        status: PackStatus,
    ) -> Result<PackStatus> {
        self.check_admin(user_id)?;
        if !matches!(
            status,
            PackStatus::Approved | PackStatus::Active | PackStatus::Blocked | PackStatus::Disabled
        ) {
            return Err(ErrorCode::ValidationFailed.into());
        }

        self.store
            .write(move |write| {
                let changed = write.execute(
                    "UPDATE sticker_packs SET status = ?2, updated_at = ?3 WHERE id = ?1",
                    (id, status, clock::now()),
                )?;
                if changed == 0 {
                    return Err(ErrorCode::StickerPackNotFound.into());
                }
                Ok(status)
            })
            .await
    }
}

fn reviewable(connection: &Connection, id: &PackId) -> Result<Pack> {
    let pack = Pack::find(connection, id)?;
    let is_reviewable = pack.scope == Scope::Store
        && matches!(
            pack.status,
            PackStatus::PendingReview | PackStatus::Approved
        );
    if is_reviewable {
        Ok(pack)
    } else {
        Err(ErrorCode::StickerPackNotFound.into())
    }
}

fn pending(connection: &Connection, pack: &Pack) -> Result<Version> {
    Version::at(connection, &pack.id, Stage::Pending)?
        .ok_or_else(|| ErrorCode::StickerPackInvalidState.into())
}
