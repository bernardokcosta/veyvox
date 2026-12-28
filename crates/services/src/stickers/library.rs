//! Packs people have without the store: private ones, and one for each space.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{
    Favorite, PackId, PackItem, PackItemId, PackStatus, Scope, StickerUpload, names,
    packs::{NewRow, Pack, Version},
};
use crate::{App, AssetId, Result};

/// The longest description, in UTF-16 units.
const MAX_DESCRIPTION: usize = 500;

/// All stickers somebody can choose from, without those of the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    private_packs: Vec<AlbumView>,
    spaces: Vec<SpaceAlbum>,
    favorites: Vec<Favorite>,
}

/// The pack of a space, if somebody made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceAlbum {
    space_id: SpaceId,
    name: String,
    icon: Option<String>,
    avatar_color: Option<String>,
    can_create: bool,
    can_manage: bool,
    pack: Option<AlbumView>,
}

/// A pack of the library for somebody who can see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumView {
    id: PackId,
    name: String,
    description: Option<String>,
    scope_type: Scope,
    space_id: Option<SpaceId>,
    creator_id: Option<UserId>,
    creator_name: Option<String>,
    current_version: i64,
    status: PackStatus,
    can_manage: bool,
    can_add: bool,
    item_count: usize,
    item_limit: i64,
    items: Vec<PackItem>,
}

/// `POST /private-sticker-packs`.
#[derive(Debug, Clone, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewAlbum {
    pub name: String,
    pub description: Option<String>,
}

/// What somebody may do with a pack of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rights {
    can_add: bool,
    can_manage: bool,
}

impl App {
    /// Whoever makes a private pack may do everything with it, everybody else
    /// nothing. That of a space follows the permissions there. The store has rules of
    /// its own, so nothing is allowed here.
    fn pack_rights(&self, pack: &Pack, user_id: UserId) -> Rights {
        match (pack.scope, pack.space_id) {
            (Scope::User, _) => {
                let is_own = pack.creator_id == Some(user_id);
                Rights {
                    can_add: is_own,
                    can_manage: is_own,
                }
            }
            (Scope::Space, Some(space_id)) => self.space_rights(space_id, user_id),
            (Scope::Space, None) | (Scope::Store, _) => Rights {
                can_add: false,
                can_manage: false,
            },
        }
    }

    fn space_rights(&self, space_id: SpaceId, user_id: UserId) -> Rights {
        let own = self
            .facts
            .space(space_id)
            .map_or(Permissions::empty(), |space| {
                space.permissions(user_id, self.facts.is_admin(user_id))
            });
        Rights {
            can_add: own.allows(Permissions::CREATE_STICKERS),
            can_manage: own.allows(Permissions::MANAGE_STICKERS),
        }
    }

    fn album_view(
        &self,
        connection: &Connection,
        pack: Pack,
        user_id: UserId,
    ) -> Result<AlbumView> {
        let items = self.items(connection, &Version::current(connection, &pack)?)?;
        let rights = self.pack_rights(&pack, user_id);

        Ok(AlbumView {
            id: pack.id,
            name: pack.name,
            description: pack.description,
            scope_type: pack.scope,
            space_id: pack.space_id,
            creator_id: pack.creator_id,
            creator_name: pack.creator_name,
            current_version: pack.current_version,
            status: pack.status,
            can_manage: rights.can_manage,
            can_add: rights.can_add,
            item_count: items.len(),
            item_limit: pack.scope.max_items(),
            items,
        })
    }

    /// All stickers somebody can choose from, without those of the store.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn sticker_library(&self, user_id: UserId) -> Result<Library> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let private_packs = Pack::list(
                    connection,
                    "WHERE scope_type = 'user' AND creator_id = ?1 AND status = 'active' ORDER BY updated_at DESC, id",
                    [user_id],
                )?;
                let spaces = app.facts.spaces_of(user_id);

                Ok(Library {
                    private_packs: private_packs
                        .into_iter()
                        .map(|pack| app.album_view(connection, pack, user_id))
                        .collect::<Result<_>>()?,
                    spaces: spaces
                        .iter()
                        .filter_map(|space| {
                            app.space_album(connection, space.id, user_id).transpose()
                        })
                        .collect::<Result<_>>()?,
                    favorites: app.favorites(connection, user_id)?,
                })
            })
            .await
    }

    fn space_album(
        &self,
        connection: &Connection,
        space_id: SpaceId,
        user_id: UserId,
    ) -> Result<Option<SpaceAlbum>> {
        let shown = connection
            .prepare_cached("SELECT name, icon, avatar_color FROM spaces WHERE id = ?1")?
            .query_row([space_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?;
        let Some((name, icon, avatar_color)) = shown else {
            return Ok(None);
        };

        let rights = self.space_rights(space_id, user_id);
        let pack = pack_of(connection, space_id)?
            .map(|pack| self.album_view(connection, pack, user_id))
            .transpose()?;
        Ok(Some(SpaceAlbum {
            space_id,
            name,
            icon,
            avatar_color,
            can_create: rights.can_add,
            can_manage: rights.can_manage,
            pack,
        }))
    }

    /// Makes a private pack.
    ///
    /// # Errors
    ///
    /// Refuses a bad name with `sticker_name_invalid` and a long description with
    /// `validation_failed`.
    pub async fn create_album(&self, user_id: UserId, new: NewAlbum) -> Result<AlbumView> {
        let name = names::check(&new.name)?;
        let description = check_description(new.description.as_deref())?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = app.insert_pack(
                    write,
                    &NewRow {
                        scope: Scope::User,
                        space_id: None,
                        name: &name,
                        description: description.as_deref(),
                        cover: None,
                        creator_id: user_id,
                    },
                )?;
                app.album_view(write, pack, user_id)
            })
            .await
    }

    /// The pack of a space, which is made if there is none. It belongs to the space
    /// and not to whoever asked first. Returns whether it is new.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, or `forbidden` whoever may neither add stickers
    /// nor manage them.
    pub async fn open_space_album(
        &self,
        user_id: UserId,
        space_id: SpaceId,
    ) -> Result<(AlbumView, bool)> {
        self.facts.space(space_id).ok_or(ErrorCode::SpaceNotFound)?;
        let rights = self.space_rights(space_id, user_id);
        if !rights.can_add && !rights.can_manage {
            return Err(ErrorCode::Forbidden.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                if let Some(pack) = pack_of(write, space_id)? {
                    return Ok((app.album_view(write, pack, user_id)?, false));
                }

                let name: String = write
                    .query_row("SELECT name FROM spaces WHERE id = ?1", [space_id], |row| {
                        row.get(0)
                    })
                    .optional()?
                    .ok_or(ErrorCode::SpaceNotFound)?;
                let pack = app.insert_pack(
                    write,
                    &NewRow {
                        scope: Scope::Space,
                        space_id: Some(space_id),
                        name: &name,
                        description: Some(&format!("Stickers from {name}")),
                        cover: None,
                        creator_id: user_id,
                    },
                )?;
                Ok((app.album_view(write, pack, user_id)?, true))
            })
            .await
    }

    /// Gives a private pack another name.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, with `forbidden` anybody but whoever made
    /// it, and with `sticker_name_invalid`.
    pub async fn rename_album(
        &self,
        user_id: UserId,
        id: PackId,
        name: String,
    ) -> Result<AlbumView> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = own_album(write, &id, user_id)?;
                let name = names::check(&name)?;

                write.execute(
                    "UPDATE sticker_packs SET name = ?2 WHERE id = ?1",
                    (&pack.id, &name),
                )?;
                write.execute(
                    "UPDATE sticker_pack_versions SET name = ?3 WHERE pack_id = ?1 AND version = ?2",
                    (&pack.id, pack.current_version, &name),
                )?;
                pack.touch(write)?;
                app.album_view(write, Pack::find(write, &pack.id)?, user_id)
            })
            .await
    }

    /// Takes a private pack away.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, and with `forbidden` anybody but whoever
    /// made it.
    pub async fn delete_album(&self, user_id: UserId, id: PackId) -> Result<()> {
        self.store
            .write(move |write| {
                let pack = own_album(write, &id, user_id)?;
                // Nobody can get it back, so not even its row is worth keeping.
                write.execute("DELETE FROM sticker_packs WHERE id = ?1", [&pack.id])?;
                Ok(())
            })
            .await
    }

    /// Makes a sticker of a picture in a pack of the library.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, with `forbidden` whoever may not add to
    /// it, with `sticker_pack_limit_exceeded`, `rate_limited`, and bad names and
    /// pictures.
    pub async fn add_album_item(
        &self,
        user_id: UserId,
        id: PackId,
        upload: StickerUpload,
    ) -> Result<PackItem> {
        // Before the work, and again when it is stored: permissions can go away.
        let (app, pack_id) = (self.clone(), id.clone());
        self.store
            .read(move |connection| app.pack_to_add_to(connection, &pack_id, user_id))
            .await?;
        let name = self.admit_sticker(user_id, &upload.name)?;
        let asset_id = self.draw_sticker(upload.image).await?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let (pack, version) = app.pack_to_add_to(write, &id, user_id)?;
                app.insert_item(write, &pack, &version, asset_id, name)
            })
            .await
    }

    fn pack_to_add_to(
        &self,
        connection: &Connection,
        id: &PackId,
        user_id: UserId,
    ) -> Result<(Pack, Version)> {
        let pack = Pack::find(connection, id)?;
        if !self.pack_rights(&pack, user_id).can_add {
            return Err(ErrorCode::Forbidden.into());
        }

        let version = Version::current(connection, &pack)?;
        super::packs::check_room(connection, &pack, &version)?;
        Ok((pack, version))
    }

    /// Puts a sticker of somebody's collection into a private pack of theirs, under
    /// its name there or another one.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`, `sticker_not_found`,
    /// `sticker_name_invalid` or `sticker_pack_limit_exceeded`.
    pub async fn add_favorite_to_album(
        &self,
        user_id: UserId,
        id: PackId,
        favorite: AssetId,
        name: Option<String>,
    ) -> Result<PackItem> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = own_album(write, &id, user_id)?;
                let kept_as: String = write
                    .query_row(
                        "SELECT name FROM personal_stickers WHERE user_id = ?1 AND sticker_id = ?2",
                        (user_id, &favorite),
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or(ErrorCode::StickerNotFound)?;
                let name = names::check(name.as_deref().unwrap_or(&kept_as))?;

                let version = Version::current(write, &pack)?;
                app.insert_item(write, &pack, &version, favorite, name)
            })
            .await
    }

    /// Gives a sticker of a pack of the library another name.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden`, `sticker_not_found` or
    /// `sticker_name_invalid`.
    pub async fn rename_album_item(
        &self,
        user_id: UserId,
        id: PackId,
        item_id: PackItemId,
        name: String,
    ) -> Result<PackItem> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = app.pack_to_manage(write, &id, user_id)?;
                let item = app.item(write, &pack, &item_id)?;
                let name = names::check(&name)?;

                write.execute(
                    "UPDATE sticker_pack_items SET name = ?2 WHERE id = ?1",
                    (item.id(), &name),
                )?;
                pack.touch(write)?;
                Ok(item.renamed(name))
            })
            .await
    }

    /// Takes a sticker out of a pack of the library.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_pack_not_found`, `forbidden` or `sticker_not_found`.
    pub async fn remove_album_item(
        &self,
        user_id: UserId,
        id: PackId,
        item_id: PackItemId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let pack = app.pack_to_manage(write, &id, user_id)?;
                let item = app.item(write, &pack, &item_id)?;
                write.execute("DELETE FROM sticker_pack_items WHERE id = ?1", [item.id()])?;
                Ok(())
            })
            .await
    }

    fn pack_to_manage(
        &self,
        connection: &Connection,
        id: &PackId,
        user_id: UserId,
    ) -> Result<Pack> {
        let pack = Pack::find(connection, id)?;
        if self.pack_rights(&pack, user_id).can_manage {
            Ok(pack)
        } else {
            Err(ErrorCode::Forbidden.into())
        }
    }
}

/// The description of a pack as it is stored.
///
/// # Errors
///
/// Refuses one that is too long with `validation_failed`.
pub(super) fn check_description(text: Option<&str>) -> Result<Option<String>> {
    let text = text.map(str::trim).filter(|text| !text.is_empty());
    if text.is_some_and(|text| text.encode_utf16().count() > MAX_DESCRIPTION) {
        return Err(ErrorCode::ValidationFailed.into());
    }
    Ok(text.map(str::to_owned))
}

fn own_album(connection: &Connection, id: &PackId, user_id: UserId) -> Result<Pack> {
    let pack = Pack::find(connection, id)?;
    if pack.scope != Scope::User {
        return Err(ErrorCode::StickerPackNotFound.into());
    }
    if pack.creator_id != Some(user_id) {
        return Err(ErrorCode::Forbidden.into());
    }
    Ok(pack)
}

fn pack_of(connection: &Connection, space_id: SpaceId) -> Result<Option<Pack>> {
    let packs = Pack::list(
        connection,
        "WHERE scope_type = 'space' AND space_id = ?1",
        [space_id],
    )?;
    Ok(packs.into_iter().next())
}
