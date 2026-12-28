//! Packs for everybody. Whoever makes one sends it to the admins, and only what they
//! approved can be found. A pack that is out there is changed in a new version, which
//! takes the same way.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{Connection, params},
};

use super::{
    PackId, PackItem, PackItemId, PackStatus, Scope, StickerUpload,
    library::check_description,
    names,
    packs::{self, NewRow, Pack, Review, Stage, Version, VersionId},
};
use crate::{App, AssetId, Result, clock};

/// A pack of the store. What is in it depends on who asks for what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorePack {
    id: PackId,
    name: String,
    description: Option<String>,
    creator_id: Option<UserId>,
    creator_name: Option<String>,
    cover_asset_id: Option<AssetId>,
    cover_url: Option<String>,
    current_version: i64,
    status: PackStatus,
    item_count: i64,
    created_at: i64,
    updated_at: i64,
    /// Whether whoever asks has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    is_installed: Option<bool>,
    /// The version that is worked on, for whoever may know.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    editing: Option<Editing>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    review: Option<Review>,
    #[serde(skip_serializing_if = "Option::is_none")]
    items: Option<Vec<PackItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Editing {
    editing_version: i64,
    editing_status: PackStatus,
}

/// What to look for in the store.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PackSearch {
    /// Words in the name or the description.
    pub q: Option<String>,
}

/// `POST /sticker-packs`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewPack {
    pub name: String,
    pub description: Option<String>,
    pub cover_asset_id: Option<String>,
}

/// `PATCH /sticker-packs/:id`. A description that is not there stays.
#[derive(Debug, Clone, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct PackChange {
    pub name: String,
    pub description: Option<String>,
}

/// A version somebody can work on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PackDraft {
    /// The first one of a new pack.
    #[serde(rename_all = "camelCase")]
    New {
        /// The pack.
        id: PackId,
        /// Its name.
        name: String,
        /// That it is a draft.
        status: PackStatus,
        /// The first.
        current_version: i64,
    },
    /// Another one of a pack that is out there.
    #[serde(rename_all = "camelCase")]
    Next {
        /// The pack.
        id: PackId,
        /// Its number.
        new_version: i64,
        /// Its id.
        version_id: VersionId,
        /// That it is a draft.
        status: PackStatus,
    },
}

impl App {
    /// A pack as everybody sees it.
    pub(super) fn store_pack(
        &self,
        connection: &Connection,
        pack: Pack,
        version: &Version,
    ) -> Result<StorePack> {
        Ok(StorePack {
            cover_url: self.cover_url(pack.cover.as_ref()),
            cover_asset_id: pack.cover,
            item_count: version.count(connection)?,
            id: pack.id,
            name: pack.name,
            description: pack.description,
            creator_id: pack.creator_id,
            creator_name: pack.creator_name,
            current_version: pack.current_version,
            status: pack.status,
            created_at: pack.created_at,
            updated_at: pack.updated_at,
            is_installed: None,
            editing: None,
            review: None,
            items: None,
        })
    }

    /// A pack as it will be once `version` is approved.
    pub(super) fn edited_pack(
        &self,
        connection: &Connection,
        mut pack: Pack,
        version: Version,
    ) -> Result<StorePack> {
        pack.cover = version.cover.clone().or(pack.cover);
        let view = self.store_pack(connection, pack, &version)?;
        Ok(StorePack {
            name: version.name,
            description: version.description,
            editing: Some(Editing {
                editing_version: version.number,
                editing_status: version.status,
            }),
            ..view
        })
    }

    /// The packs everybody can have, those that changed last first.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn browse_packs(
        &self,
        visitor: Option<UserId>,
        search: PackSearch,
    ) -> Result<Vec<StorePack>> {
        let app = self.clone();
        let wanted = search.q.unwrap_or_default().trim().to_lowercase();
        self.store
            .read(move |connection| {
                let packs = Pack::list(
                    connection,
                    "WHERE scope_type = 'store' AND status IN ('approved', 'active') ORDER BY updated_at DESC, id",
                    [],
                )?;
                packs
                    .into_iter()
                    .filter(|pack| {
                        is_about(&pack.name, &wanted)
                            || pack
                                .description
                                .as_deref()
                                .is_some_and(|text| is_about(text, &wanted))
                    })
                    .map(|pack| {
                        let is_installed = is_installed(connection, visitor, &pack.id)?;
                        let version = Version::current(connection, &pack)?;
                        Ok(StorePack {
                            is_installed: Some(is_installed),
                            ..app.store_pack(connection, pack, &version)?
                        })
                    })
                    .collect()
            })
            .await
    }

    /// A pack with its stickers. One that is not approved can be seen by whoever made
    /// it and by admins, as they last sent it in.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`.
    pub async fn store_pack_for(&self, visitor: Option<UserId>, id: PackId) -> Result<StorePack> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let pack = in_store(connection, &id)?;
                let is_theirs = visitor.is_some_and(|user_id| app.can_edit(&pack, user_id));
                if !pack.status.is_public() && !is_theirs {
                    return Err(ErrorCode::StickerPackNotFound.into());
                }

                let submitted = if matches!(
                    pack.status,
                    PackStatus::PendingReview | PackStatus::Rejected
                ) {
                    Version::at(connection, &pack.id, Stage::Submitted)?
                } else {
                    None
                };
                let version = submitted.map_or_else(|| Version::current(connection, &pack), Ok)?;
                let is_installed = is_installed(connection, visitor, &pack.id)?;
                app.whole_pack(connection, pack, &version, is_installed)
            })
            .await
    }

    fn whole_pack(
        &self,
        connection: &Connection,
        pack: Pack,
        version: &Version,
        is_installed: bool,
    ) -> Result<StorePack> {
        Ok(StorePack {
            is_installed: Some(is_installed),
            review: Some(pack.review.clone()),
            items: Some(self.items(connection, version)?),
            ..self.store_pack(connection, pack, version)?
        })
    }

    /// Whether somebody made a pack, or is an admin.
    fn can_edit(&self, pack: &Pack, user_id: UserId) -> bool {
        pack.creator_id == Some(user_id) || self.facts.is_admin(user_id)
    }

    /// The packs of the store somebody has.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn installed_packs(&self, user_id: UserId) -> Result<Vec<StorePack>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let packs = Pack::list(
                    connection,
                    "JOIN user_installed_packs ON pack_id = sticker_packs.id \
                     WHERE user_id = ?1 AND scope_type = 'store' AND status IN ('approved', 'active') \
                     ORDER BY installed_at, sticker_packs.id",
                    [user_id],
                )?;
                packs
                    .into_iter()
                    .map(|pack| {
                        let version = Version::current(connection, &pack)?;
                        app.whole_pack(connection, pack, &version, true)
                    })
                    .collect()
            })
            .await
    }

    /// Puts a pack of the store among those somebody chooses from.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`.
    pub async fn install_pack(&self, user_id: UserId, id: PackId) -> Result<()> {
        self.store
            .write(move |write| {
                let pack = in_store(write, &id)?;
                if !pack.status.is_public() {
                    return Err(ErrorCode::StickerPackNotFound.into());
                }
                write.execute(
                    "INSERT INTO user_installed_packs (user_id, pack_id, installed_at) VALUES (?1, ?2, ?3) \
                     ON CONFLICT DO NOTHING",
                    (user_id, &pack.id, clock::now()),
                )?;
                Ok(())
            })
            .await
    }

    /// Takes a pack away from somebody, if they have it.
    ///
    /// # Errors
    ///
    /// Fails if that cannot be stored.
    pub async fn uninstall_pack(&self, user_id: UserId, id: PackId) -> Result<()> {
        self.store
            .write(move |write| {
                write.execute(
                    "DELETE FROM user_installed_packs WHERE user_id = ?1 AND pack_id = ?2",
                    (user_id, id),
                )?;
                Ok(())
            })
            .await
    }

    /// Starts a pack for the store.
    ///
    /// # Errors
    ///
    /// Refuses a bad name with `sticker_name_invalid`, a long description with
    /// `validation_failed`, and a cover that is no sticker with `sticker_not_found`.
    pub async fn create_pack(&self, user_id: UserId, new: NewPack) -> Result<PackDraft> {
        let name = names::check(&new.name)?;
        let description = check_description(new.description.as_deref())?;
        let cover: Option<AssetId> = new
            .cover_asset_id
            .filter(|id| !id.is_empty())
            .map(|id| id.parse())
            .transpose()
            .map_err(|_| ErrorCode::ValidationFailed)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                if let Some(cover) = &cover {
                    let is_there: bool = write.query_row(
                        "SELECT EXISTS (SELECT 1 FROM sticker_assets WHERE id = ?1)",
                        [cover],
                        |row| row.get(0),
                    )?;
                    if !is_there {
                        return Err(ErrorCode::StickerNotFound.into());
                    }
                }

                let pack = app.insert_pack(
                    write,
                    &NewRow {
                        scope: Scope::Store,
                        space_id: None,
                        name: &name,
                        description: description.as_deref(),
                        cover: cover.as_ref(),
                        creator_id: user_id,
                    },
                )?;
                Ok(PackDraft::New {
                    id: pack.id,
                    name: pack.name,
                    status: pack.status,
                    current_version: pack.current_version,
                })
            })
            .await
    }

    /// The packs somebody made for the store, as they last changed them.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn created_packs(&self, user_id: UserId) -> Result<Vec<StorePack>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let packs = Pack::list(
                    connection,
                    "WHERE creator_id = ?1 AND scope_type = 'store' AND status <> 'deleted' \
                     ORDER BY updated_at DESC, id",
                    [user_id],
                )?;
                packs
                    .into_iter()
                    .map(|pack| app.pack_in_work(connection, pack))
                    .collect()
            })
            .await
    }

    /// A pack with the version that is worked on, or the one people see if there is
    /// no other.
    fn pack_in_work(&self, connection: &Connection, pack: Pack) -> Result<StorePack> {
        let review = pack.review.clone();
        let editing = Version::at(connection, &pack.id, Stage::Unpublished)?;
        let is_editing = editing.is_some();
        let version = editing.map_or_else(|| Version::current(connection, &pack), Ok)?;

        let review = Review {
            notes: version.review.notes.clone().or(review.notes),
            reviewed_by: version.review.reviewed_by.or(review.reviewed_by),
            reviewed_at: version.review.reviewed_at.or(review.reviewed_at),
        };
        let view = self.edited_pack(connection, pack, version)?;
        Ok(StorePack {
            editing: view.editing.clone().filter(|_| is_editing),
            review: Some(review),
            ..view
        })
    }

    /// A pack to work on, with its stickers.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, and with `forbidden` anybody but whoever
    /// made it and admins.
    pub async fn pack_to_edit(&self, user_id: UserId, id: PackId) -> Result<StorePack> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let pack = in_store(connection, &id)?;
                if !app.can_edit(&pack, user_id) {
                    return Err(ErrorCode::Forbidden.into());
                }

                let version = Version::at(connection, &pack.id, Stage::Unpublished)?
                    .map_or_else(|| Version::current(connection, &pack), Ok)?;
                let items = app.items(connection, &version)?;
                let editing = Some(Editing {
                    editing_version: version.number,
                    editing_status: version.status,
                });
                Ok(StorePack {
                    items: Some(items),
                    editing,
                    ..app.pack_in_work(connection, pack)?
                })
            })
            .await
    }

    /// Changes the name and the description of the version that is worked on. Of a
    /// pack nobody has seen yet, they are its own.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`,
    /// `sticker_pack_invalid_state` if no version can be changed,
    /// `sticker_name_invalid`, or a long description with `validation_failed`.
    pub async fn change_pack(&self, user_id: UserId, id: PackId, change: PackChange) -> Result<()> {
        let name = names::check(&change.name)?;
        self.store
            .write(move |write| {
                let (pack, version) = editable(write, &id, user_id)?;
                let description = match change.description {
                    Some(text) => check_description(Some(&text))?,
                    None => version.description,
                };

                write.execute(
                    "UPDATE sticker_pack_versions SET name = ?2, description = ?3 WHERE id = ?1",
                    (&version.id, &name, &description),
                )?;
                if pack.status != PackStatus::Approved {
                    write.execute(
                        "UPDATE sticker_packs SET name = ?2, description = ?3 WHERE id = ?1",
                        (&pack.id, &name, &description),
                    )?;
                }
                pack.touch(write)
            })
            .await
    }

    /// Makes a sticker of a picture in the version that is worked on.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`,
    /// `sticker_pack_invalid_state`, `sticker_pack_limit_exceeded`, `rate_limited`,
    /// and bad names and pictures.
    pub async fn add_pack_item(
        &self,
        user_id: UserId,
        id: PackId,
        upload: StickerUpload,
    ) -> Result<PackItem> {
        // Before the work, and again when it is stored: it can be sent in meanwhile.
        let pack_id = id.clone();
        self.store
            .read(move |connection| {
                let (pack, version) = editable(connection, &pack_id, user_id)?;
                packs::check_room(connection, &pack, &version)
            })
            .await?;
        let name = self.admit_sticker(user_id, &upload.name)?;
        let asset_id = self.draw_sticker(upload.image).await?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let (pack, version) = editable(write, &id, user_id)?;
                let item = app.insert_item(write, &pack, &version, asset_id, name)?;
                pack.touch(write)?;
                Ok(item)
            })
            .await
    }

    /// Takes a sticker out of the version that is worked on.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`, `sticker_not_found`, or
    /// `sticker_pack_invalid_state` for one of a version that cannot be changed.
    pub async fn remove_pack_item(
        &self,
        user_id: UserId,
        id: PackId,
        item_id: PackItemId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let (pack, version) = editable(write, &id, user_id)?;
                let item = app.item(write, &pack, &item_id)?;
                if *item.version_id() != version.id {
                    return Err(ErrorCode::StickerPackInvalidState.into());
                }
                write.execute("DELETE FROM sticker_pack_items WHERE id = ?1", [item.id()])?;
                Ok(())
            })
            .await
    }

    /// Puts the stickers of the version that is worked on in another order.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`,
    /// `sticker_pack_invalid_state`, or `validation_failed` if these are not all of
    /// its stickers, each once.
    pub async fn order_pack_items(
        &self,
        user_id: UserId,
        id: PackId,
        order: Vec<PackItemId>,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let (_, version) = editable(write, &id, user_id)?;
                let items = app.items(write, &version)?;
                let is_whole = order.len() == items.len()
                    && items.iter().all(|item| order.contains(item.id()));
                if !is_whole {
                    return Err(ErrorCode::ValidationFailed.into());
                }

                for (place, item_id) in (0_i64..).zip(&order) {
                    write.execute(
                        "UPDATE sticker_pack_items SET sort_order = ?2 WHERE id = ?1",
                        (item_id, place),
                    )?;
                }
                Ok(())
            })
            .await
    }

    /// Sends the version that is worked on to the admins.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`,
    /// `sticker_pack_invalid_state`, or an empty one with `validation_failed`.
    pub async fn submit_pack(&self, user_id: UserId, id: PackId) -> Result<PackStatus> {
        self.store
            .write(move |write| {
                let (pack, version) = editable(write, &id, user_id)?;
                if version.count(write)? == 0 {
                    return Err(ErrorCode::ValidationFailed.into());
                }

                write.execute(
                    "UPDATE sticker_pack_versions SET status = ?2, review_notes = NULL, reviewed_by = NULL, \
                                                      reviewed_at = NULL WHERE id = ?1",
                    (&version.id, PackStatus::PendingReview),
                )?;
                if pack.status != PackStatus::Approved {
                    write.execute(
                        "UPDATE sticker_packs SET status = ?2, review_notes = NULL WHERE id = ?1",
                        (&pack.id, PackStatus::PendingReview),
                    )?;
                }
                pack.touch(write)?;
                Ok(PackStatus::PendingReview)
            })
            .await
    }

    /// Starts another version of a pack that is out there, with the same stickers.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`, or
    /// `sticker_pack_invalid_state` if the pack is not approved or has one already.
    pub async fn start_pack_version(&self, user_id: UserId, id: PackId) -> Result<PackDraft> {
        self.store
            .write(move |write| {
                let pack = own(write, &id, user_id)?;
                if pack.status != PackStatus::Approved
                    || Version::at(write, &pack.id, Stage::Unpublished)?.is_some()
                {
                    return Err(ErrorCode::StickerPackInvalidState.into());
                }
                let current = Version::current(write, &pack)?;
                copy(write, pack, &current)
            })
            .await
    }

    /// Takes a pack out of the store for good.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, and with `forbidden` anybody but whoever
    /// made it and admins.
    pub async fn delete_pack(&self, user_id: UserId, id: PackId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = in_store(write, &id)?;
                if !app.can_edit(&pack, user_id) {
                    return Err(ErrorCode::Forbidden.into());
                }
                write.execute(
                    "UPDATE sticker_packs SET status = 'deleted' WHERE id = ?1",
                    [&pack.id],
                )?;
                pack.touch(write)
            })
            .await
    }
}

/// Starts the next version of a pack with the stickers of `from`.
fn copy(write: &Write<'_>, pack: Pack, from: &Version) -> Result<PackDraft> {
    let version_id = VersionId::random();
    let number: i64 = write.query_row(
        "SELECT max(version) + 1 FROM sticker_pack_versions WHERE pack_id = ?1",
        [&pack.id],
        |row| row.get(0),
    )?;
    let now = clock::now();

    write.execute(
        "INSERT INTO sticker_pack_versions (id, pack_id, version, name, description, cover_asset_id, status, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            version_id,
            pack.id,
            number,
            from.name,
            from.description,
            from.cover,
            PackStatus::Draft,
            now
        ],
    )?;
    write.execute(
        "INSERT INTO sticker_pack_items (id, pack_id, version_id, asset_id, name, sort_order, status, created_at) \
         SELECT lower(hex(randomblob(16))), pack_id, ?2, asset_id, name, sort_order, status, ?3 \
         FROM sticker_pack_items WHERE version_id = ?1 AND status = 'active'",
        (&from.id, &version_id, now),
    )?;
    Ok(PackDraft::Next {
        id: pack.id,
        new_version: number,
        version_id,
        status: PackStatus::Draft,
    })
}

fn is_about(text: &str, wanted: &str) -> bool {
    text.to_lowercase().contains(wanted)
}

fn is_installed(connection: &Connection, user_id: Option<UserId>, id: &PackId) -> Result<bool> {
    let Some(user_id) = user_id else {
        return Ok(false);
    };
    let is_installed = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM user_installed_packs WHERE user_id = ?1 AND pack_id = ?2)",
        )?
        .query_row((user_id, id), |row| row.get(0))?;
    Ok(is_installed)
}

fn in_store(connection: &Connection, id: &PackId) -> Result<Pack> {
    let pack = Pack::find(connection, id)?;
    if pack.scope == Scope::Store {
        Ok(pack)
    } else {
        Err(ErrorCode::StickerPackNotFound.into())
    }
}

fn own(connection: &Connection, id: &PackId, user_id: UserId) -> Result<Pack> {
    let pack = in_store(connection, id)?;
    if pack.creator_id == Some(user_id) {
        Ok(pack)
    } else {
        Err(ErrorCode::Forbidden.into())
    }
}

/// A pack of somebody with the version they can change.
fn editable(connection: &Connection, id: &PackId, user_id: UserId) -> Result<(Pack, Version)> {
    let pack = own(connection, id, user_id)?;
    let is_open = matches!(
        pack.status,
        PackStatus::Draft | PackStatus::Rejected | PackStatus::Approved
    );
    let version = Version::at(connection, &pack.id, Stage::Editable)?
        .filter(|_| is_open)
        .ok_or(ErrorCode::StickerPackInvalidState)?;
    Ok((pack, version))
}
