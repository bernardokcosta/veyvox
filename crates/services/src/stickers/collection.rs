//! The stickers somebody keeps for themselves.

use serde::Serialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{StickerUpload, names, token::token};
use crate::{App, AssetId, Failure, Refusal, Result, clock};

/// As many as somebody can keep.
const MAX_STICKERS: i64 = 200;

/// A sticker of somebody's collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sticker {
    /// Its picture.
    pub id: AssetId,
    /// What its owner calls it.
    pub name: String,
    /// How it is written in a message.
    pub token: String,
}

/// The same, with when it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    #[serde(flatten)]
    sticker: Sticker,
    created_at: i64,
}

impl App {
    fn sticker(&self, id: AssetId, name: String) -> Sticker {
        Sticker {
            token: token(&self.settings.public_origin, &id),
            id,
            name,
        }
    }

    /// Somebody's stickers, newest first.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn stickers_of(&self, user_id: UserId) -> Result<Vec<Sticker>> {
        let app = self.clone();
        let favorites = self
            .store
            .read(move |connection| app.favorites(connection, user_id))
            .await?;
        Ok(favorites
            .into_iter()
            .map(|favorite| favorite.sticker)
            .collect())
    }

    pub(super) fn favorites(
        &self,
        connection: &Connection,
        user_id: UserId,
    ) -> Result<Vec<Favorite>> {
        connection
            .prepare_cached(
                "SELECT sticker_id, name, created_at FROM personal_stickers WHERE user_id = ?1 \
                 ORDER BY created_at DESC, sticker_id",
            )?
            .query_map([user_id], |row| {
                Ok(Favorite {
                    sticker: self.sticker(row.get(0)?, row.get(1)?),
                    created_at: row.get(2)?,
                })
            })?
            .map(|favorite| favorite.map_err(Failure::from))
            .collect()
    }

    /// Makes a sticker of a picture and keeps it for whoever sent it.
    ///
    /// # Errors
    ///
    /// Refuses a bad name with `sticker_name_invalid`, more than somebody can keep
    /// with `sticker_collection_full`, too many at once with `rate_limited`, and bad
    /// pictures.
    pub async fn upload_sticker(&self, user_id: UserId, upload: StickerUpload) -> Result<Sticker> {
        let name = self.admit_sticker(user_id, &upload.name)?;
        // Before the work, and again when it is stored.
        self.store
            .read(move |connection| check_room(connection, user_id))
            .await?;

        let id = self.draw_sticker(upload.image).await?;
        self.collect(user_id, id, name).await
    }

    /// Keeps a sticker somebody has seen here. One they have stays as it is.
    ///
    /// # Errors
    ///
    /// Refuses one of another instance with `sticker_not_local`, one that is gone with
    /// `sticker_not_found`, a bad name with `sticker_name_invalid`, and more than
    /// somebody can keep with `sticker_collection_full`.
    pub async fn collect_sticker(
        &self,
        user_id: UserId,
        id: AssetId,
        written_as: &str,
        name: &str,
    ) -> Result<Sticker> {
        if written_as != token(&self.settings.public_origin, &id) {
            return Err(ErrorCode::StickerNotLocal.into());
        }
        let name = names::check(name)?;
        self.collect(user_id, id, name).await
    }

    async fn collect(&self, user_id: UserId, id: AssetId, name: String) -> Result<Sticker> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let is_there: bool = write.query_row(
                    "SELECT EXISTS (SELECT 1 FROM sticker_assets WHERE id = ?1)",
                    [&id],
                    |row| row.get(0),
                )?;
                if !is_there {
                    return Err(ErrorCode::StickerNotFound.into());
                }

                let has: Option<String> = write
                    .query_row(
                        "SELECT name FROM personal_stickers WHERE user_id = ?1 AND sticker_id = ?2",
                        (user_id, &id),
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(name) = has {
                    return Ok(app.sticker(id, name));
                }

                check_room(write, user_id)?;
                write.execute(
                    "INSERT INTO personal_stickers (user_id, sticker_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
                    (user_id, &id, &name, clock::now()),
                )?;
                Ok(app.sticker(id, name))
            })
            .await
    }

    /// Gives a sticker of somebody another name.
    ///
    /// # Errors
    ///
    /// Refuses a bad one with `sticker_name_invalid`, and a sticker they do not have
    /// with `sticker_not_found`.
    pub async fn rename_sticker(
        &self,
        user_id: UserId,
        id: AssetId,
        name: &str,
    ) -> Result<Sticker> {
        let sticker = self.sticker(id, names::check(name)?);
        self.store
            .write(move |write| {
                let changed = write.execute(
                    "UPDATE personal_stickers SET name = ?3 WHERE user_id = ?1 AND sticker_id = ?2",
                    (user_id, &sticker.id, &sticker.name),
                )?;
                if changed == 0 {
                    return Err(ErrorCode::StickerNotFound.into());
                }
                Ok(sticker)
            })
            .await
    }

    /// Takes a sticker out of somebody's collection, if it is there.
    ///
    /// # Errors
    ///
    /// Fails if that cannot be stored.
    pub async fn drop_sticker(&self, user_id: UserId, id: AssetId) -> Result<()> {
        self.store
            .write(move |write| {
                write.execute(
                    "DELETE FROM personal_stickers WHERE user_id = ?1 AND sticker_id = ?2",
                    (user_id, id),
                )?;
                Ok(())
            })
            .await
    }
}

fn check_room(connection: &Connection, user_id: UserId) -> Result<()> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM personal_stickers WHERE user_id = ?1",
        [user_id],
        |row| row.get(0),
    )?;
    if count >= MAX_STICKERS {
        return Err(Refusal::new(ErrorCode::StickerCollectionFull)
            .with("max", MAX_STICKERS)
            .into());
    }
    Ok(())
}
