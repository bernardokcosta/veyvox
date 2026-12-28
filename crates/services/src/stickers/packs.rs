//! Packs of stickers, as far as they are the same whoever they are for.
//!
//! A pack has versions, and each version its own items. What people see is the current
//! one. A pack of the store can have another that is being worked on or reviewed.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{
        self, Connection, OptionalExtension, Params, Row, ToSql,
        types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
    },
};

use super::token::{token, url};
use crate::{App, AssetId, Failure, Refusal, Result, accounts::tokens::to_hex, clock};

macro_rules! text_ids {
    ($($(#[$documentation:meta])* $name:ident,)+) => {$(
        $(#[$documentation])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub(super) fn random() -> Self {
                Self(to_hex(&rand::random::<[u8; 16]>()))
            }
        }

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Ok(Self(text.to_owned()))
            }
        }

        impl ToSql for $name {
            fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
                self.0.to_sql(target)
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                String::column_result(value).map(Self)
            }
        }
    )+};
}

text_ids! {
    /// A pack.
    PackId,
    /// One version of a pack.
    VersionId,
    /// A sticker in a pack.
    PackItemId,
}

/// The value in the database has no meaning here.
#[derive(Debug, thiserror::Error)]
#[error("{0} means nothing")]
struct Meaningless(String);

macro_rules! stored_as_text {
    ($name:ident { $($variant:ident => $text:literal,)+ }) => {
        impl ToSql for $name {
            fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
                let text = match self {
                    $(Self::$variant => $text,)+
                };
                text.to_sql(target)
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($text => Ok(Self::$variant),)+
                    other => Err(FromSqlError::other(Meaningless(other.to_owned()))),
                }
            }
        }
    };
}

/// Who a pack is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Whoever made it.
    User,
    /// The members of a space.
    Space,
    /// Everybody.
    Store,
}

stored_as_text!(Scope {
    User => "user",
    Space => "space",
    Store => "store",
});

impl Scope {
    /// How many stickers such a pack can hold.
    pub(super) const fn max_items(self) -> i64 {
        match self {
            Self::User => 30,
            Self::Space => 50,
            Self::Store => 100,
        }
    }
}

/// What can be done with a pack, or a version of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackStatus {
    /// Being made.
    Draft,
    /// Waiting for an admin.
    PendingReview,
    /// Everybody can have it.
    Approved,
    /// An admin said no. It can be changed and sent again.
    Rejected,
    /// Gone.
    Deleted,
    /// Everybody it is for can have it.
    Active,
    /// Taken out of the store.
    Disabled,
    /// Taken out of the store because of what it shows.
    Blocked,
}

stored_as_text!(PackStatus {
    Draft => "draft",
    PendingReview => "pending_review",
    Approved => "approved",
    Rejected => "rejected",
    Deleted => "deleted",
    Active => "active",
    Disabled => "disabled",
    Blocked => "blocked",
});

impl PackStatus {
    /// Whether people can find it.
    pub(super) const fn is_public(self) -> bool {
        matches!(self, Self::Approved | Self::Active)
    }
}

/// What an admin said about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Review {
    #[serde(rename = "reviewNotes")]
    pub(super) notes: Option<String>,
    pub(super) reviewed_by: Option<UserId>,
    pub(super) reviewed_at: Option<i64>,
}

impl Review {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            notes: row.get("review_notes")?,
            reviewed_by: row.get("reviewed_by")?,
            reviewed_at: row.get("reviewed_at")?,
        })
    }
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
            review: Review::read(row)?,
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
            review: Review::read(row)?,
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

/// A sticker of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackItem {
    id: PackItemId,
    pack_id: PackId,
    version_id: VersionId,
    asset_id: AssetId,
    name: String,
    token: String,
    sort_order: i64,
    status: PackStatus,
    created_at: i64,
}

impl App {
    /// Creates a pack with its first version, empty.
    pub(super) fn insert_pack(&self, write: &Write<'_>, new: &NewRow<'_>) -> Result<Pack> {
        let id = PackId::random();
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
                VersionId::random(),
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
            id: PackItemId::random(),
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

impl PackItem {
    pub(super) const fn version_id(&self) -> &VersionId {
        &self.version_id
    }

    pub(super) const fn id(&self) -> &PackItemId {
        &self.id
    }

    pub(super) fn renamed(self, name: String) -> Self {
        Self { name, ..self }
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
