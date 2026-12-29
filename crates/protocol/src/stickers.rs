//! Stickers: how one is written in a message, and the packs people choose from.

use serde::{Deserialize, Serialize};
use url::Url;
use veyvox_domain::{
    ids::{SpaceId, UserId},
    stickers::{AssetId, PackId, PackItemId, PackStatus, Scope, VersionId},
};

/// Whether a message is a sticker, which is stored as its address.
#[must_use]
pub fn is_sticker(content: &str) -> bool {
    sticker_address(content).is_some()
}

/// Where the picture is, if a message is a sticker.
#[must_use]
pub fn sticker_address(content: &str) -> Option<&str> {
    let address = content.strip_prefix("sticker:")?;
    // Written like this and in no other way: with a password or a query it is text.
    let is_sticker = Url::parse(address).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && asset_at(url.path()).is_some()
            && url.as_str() == address
    });
    is_sticker.then_some(address)
}

/// Which picture it is, if a message is a sticker.
#[must_use]
pub fn sticker_asset(content: &str) -> Option<AssetId> {
    let url = Url::parse(sticker_address(content)?).ok()?;
    asset_at(url.path())
}

fn asset_at(path: &str) -> Option<AssetId> {
    path.strip_prefix("/api/stickers/assets/")?
        .strip_suffix(".webp")?
        .parse()
        .ok()
}

/// A sticker of somebody's collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    /// Its picture.
    pub id: AssetId,
    /// What its owner calls it.
    pub name: String,
    /// How it is written in a message.
    pub token: String,
}

/// The same, with when it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    /// The sticker.
    #[serde(flatten)]
    pub sticker: Sticker,
    /// When, in milliseconds.
    pub created_at: i64,
}

/// All stickers somebody can choose from, without those of the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Library {
    pub private_packs: Vec<AlbumView>,
    pub spaces: Vec<SpaceAlbum>,
    pub favorites: Vec<Favorite>,
}

/// The pack of a space, if somebody made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SpaceAlbum {
    pub space_id: SpaceId,
    pub name: String,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
    pub can_create: bool,
    pub can_manage: bool,
    pub pack: Option<AlbumView>,
}

/// A pack of the library for somebody who can see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct AlbumView {
    pub id: PackId,
    pub name: String,
    pub description: Option<String>,
    pub scope_type: Scope,
    pub space_id: Option<SpaceId>,
    pub creator_id: Option<UserId>,
    pub creator_name: Option<String>,
    pub current_version: i64,
    pub status: PackStatus,
    pub can_manage: bool,
    pub can_add: bool,
    pub item_count: usize,
    pub item_limit: i64,
    pub items: Vec<PackItem>,
}

/// A sticker of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct PackItem {
    pub id: PackItemId,
    pub pack_id: PackId,
    pub version_id: VersionId,
    pub asset_id: AssetId,
    pub name: String,
    pub token: String,
    pub sort_order: i64,
    pub status: PackStatus,
    pub created_at: i64,
}

/// A pack of the store. What is in it depends on who asks for what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct StorePack {
    pub id: PackId,
    pub name: String,
    pub description: Option<String>,
    pub creator_id: Option<UserId>,
    pub creator_name: Option<String>,
    pub cover_asset_id: Option<AssetId>,
    pub cover_url: Option<String>,
    pub current_version: i64,
    pub status: PackStatus,
    pub item_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// Whether whoever asks has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_installed: Option<bool>,
    /// The version that is worked on, for whoever may know.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub editing: Option<Editing>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<PackItem>>,
}

/// The version of a pack that is worked on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Editing {
    pub editing_version: i64,
    pub editing_status: PackStatus,
}

/// What an admin said about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Review {
    #[serde(rename = "reviewNotes")]
    pub notes: Option<String>,
    pub reviewed_by: Option<UserId>,
    pub reviewed_at: Option<i64>,
}

/// A version somebody can work on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// A new sticker, for somebody's own or for a pack.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerUpload {
    /// What it is called.
    pub name: String,
    /// Its picture in base64.
    pub image: String,
}

/// Another name for a sticker or a private pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Name {
    pub name: String,
}

/// `POST /stickers/:id/collect`: somebody keeps what another one sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collect {
    /// How it is written in a message.
    pub token: String,
    /// What it is called from now on.
    pub name: String,
}

/// `POST /private-sticker-packs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewAlbum {
    pub name: String,
    pub description: Option<String>,
}

/// `POST /private-sticker-packs/:id/items/from-favorite`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromFavorite {
    /// The [`AssetId`] of one of the own stickers.
    pub favorite_id: String,
    /// What it is called in the pack, if not the same.
    pub name: Option<String>,
}

/// Which packs of the store somebody looks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSearch {
    /// Words in the name or the description.
    pub q: Option<String>,
}

/// `POST /sticker-packs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewPack {
    pub name: String,
    pub description: Option<String>,
    pub cover_asset_id: Option<String>,
}

/// `PATCH /sticker-packs/:id`. A description that is not there stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct PackChange {
    pub name: String,
    pub description: Option<String>,
}

/// `PUT /sticker-packs/:id/items/order`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    /// All stickers of the pack.
    pub item_ids: Vec<PackItemId>,
}

/// What a pack is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewStatus {
    pub success: bool,
    pub status: PackStatus,
}

impl From<PackStatus> for NewStatus {
    fn from(status: PackStatus) -> Self {
        Self {
            success: true,
            status,
        }
    }
}

/// Which packs an admin wants to see.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFilter {
    /// Only those with this status.
    pub status: Option<String>,
    /// Only those with this in their name.
    pub q: Option<String>,
}

/// `POST /admin/sticker-packs/:id/reject`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// Why, for whoever made it.
    pub review_notes: Option<String>,
}

/// `POST /admin/sticker-packs/:id/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct WantedStatus {
    pub status: PackStatus,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn pack(more: &Value) -> StorePack {
        let mut pack = json!({
            "id": "a", "name": "Cats", "description": null, "creatorId": "7", "creatorName": "Alice",
            "coverAssetId": null, "coverUrl": null, "currentVersion": 1, "status": "approved",
            "itemCount": 3, "createdAt": 1, "updatedAt": 2,
        });
        for (name, value) in more.as_object().unwrap() {
            pack[name] = value.clone();
        }
        serde_json::from_value(pack).unwrap()
    }

    #[test]
    fn a_pack_of_the_store_can_leave_out_what_its_reader_may_not_know() {
        let pack = pack(&json!({}));

        assert_eq!(pack.is_installed, None);
        assert_eq!(pack.editing, None);
        assert_eq!(pack.items, None);
        assert_eq!(pack.review.and_then(|review| review.notes), None);
    }

    #[test]
    fn a_pack_says_what_is_worked_on_and_what_an_admin_said() {
        let pack = pack(&json!({
            "isInstalled": true, "editingVersion": 2, "editingStatus": "rejected",
            "reviewNotes": "too dark", "reviewedBy": "8", "reviewedAt": 5,
        }));

        assert_eq!(pack.is_installed, Some(true));
        let editing = pack.editing.unwrap();
        assert_eq!(editing.editing_version, 2);
        assert_eq!(editing.editing_status, PackStatus::Rejected);
        assert_eq!(pack.review.unwrap().notes.as_deref(), Some("too dark"));
    }

    #[test]
    fn a_draft_is_the_first_or_another_one() {
        let first = json!({"id": "a", "name": "Cats", "status": "draft", "currentVersion": 1});
        let next = json!({"id": "a", "newVersion": 2, "versionId": "v", "status": "draft"});

        let first = serde_json::from_value::<PackDraft>(first).unwrap();
        assert!(matches!(first, PackDraft::New { .. }));
        let next = serde_json::from_value::<PackDraft>(next).unwrap();
        assert!(matches!(next, PackDraft::Next { new_version: 2, .. }));
    }

    #[test]
    fn a_sticker_is_the_address_of_one_and_nothing_else() {
        let asset = format!(
            "https://example.com/api/stickers/assets/{}.webp",
            "a".repeat(64)
        );

        assert!(is_sticker(&format!("sticker:{asset}")));
        let id = sticker_asset(&format!("sticker:{asset}")).unwrap();
        assert_eq!(id.as_str(), "a".repeat(64));
        for text in [
            asset.clone(),
            format!("sticker:{asset}?x"),
            format!("sticker:{asset} hi"),
            "sticker:https://example.com/a.webp".to_owned(),
        ] {
            assert!(!is_sticker(&text), "{text}");
        }
    }
}
