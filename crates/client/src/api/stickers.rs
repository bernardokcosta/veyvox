//! Stickers and their packs. See `docs/systems/uploads.md`, "Stickers".

use base64::{Engine as _, prelude::BASE64_STANDARD};
use reqwest::Method;
use veyvox_domain::{
    ids::SpaceId,
    stickers::{AssetId, PackId, PackItemId},
};
use veyvox_protocol::stickers::{
    AlbumView, Collect, FromFavorite, Library, Name, NewAlbum, NewPack, NewStatus, PackChange,
    PackDraft, PackItem, Rejection, Sticker, StickerUpload, StorePack,
};

use super::{Answer, Api, with};

/// A picture as it is sent.
fn upload(name: &str, picture: &[u8]) -> StickerUpload {
    StickerUpload {
        name: name.to_owned(),
        image: BASE64_STANDARD.encode(picture),
    }
}

/// Somebody's own.
impl Api {
    /// The own stickers, newest first.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn stickers(&self) -> Answer<Vec<Sticker>> {
        self.get("/stickers").await
    }

    /// Makes a sticker of a picture.
    ///
    /// # Errors
    ///
    /// `sticker_collection_full`, `sticker_name_invalid`, `rate_limited`, and what is wrong
    /// with the picture.
    pub async fn upload_sticker(&self, name: &str, picture: &[u8]) -> Answer<Sticker> {
        self.ask(Method::POST, "/stickers", Some(&upload(name, picture)))
            .await
    }

    /// Keeps a sticker that is on this server. One that is there stays as it is.
    ///
    /// # Errors
    ///
    /// `sticker_not_local` for one of another server, `sticker_collection_full`.
    pub async fn collect_sticker(&self, id: &AssetId, token: &str, name: &str) -> Answer<Sticker> {
        let body = Collect {
            token: token.to_owned(),
            name: name.to_owned(),
        };
        let path = format!("/stickers/{}/collect", id.as_str());
        self.ask(Method::POST, &path, Some(&body)).await
    }

    /// Calls an own sticker something else.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`, or `sticker_not_found`.
    pub async fn rename_sticker(&self, id: &AssetId, name: &str) -> Answer<Sticker> {
        let path = format!("/stickers/{}", id.as_str());
        self.ask(Method::PATCH, &path, Some(&named(name))).await
    }

    /// Takes a sticker out of the own ones. Messages keep it.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn drop_sticker(&self, id: &AssetId) -> Answer<()> {
        let path = format!("/stickers/{}", id.as_str());
        self.tell(Method::DELETE, &path, None::<&()>).await
    }
}

/// Packs of somebody and of spaces.
impl Api {
    /// All stickers one can choose from, without those of the store.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn sticker_library(&self) -> Answer<Library> {
        self.get("/sticker-library").await
    }

    /// The pack of a space, which is made if it has none.
    ///
    /// # Errors
    ///
    /// Refused without `CREATE_STICKERS` and `MANAGE_STICKERS`.
    pub async fn open_space_album(&self, space: SpaceId) -> Answer<AlbumView> {
        let path = format!("/spaces/{space}/sticker-pack");
        self.ask(Method::POST, &path, None::<&()>).await
    }

    /// Makes a pack only its owner sees.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`.
    pub async fn create_album(&self, new: &NewAlbum) -> Answer<AlbumView> {
        self.ask(Method::POST, "/private-sticker-packs", Some(new))
            .await
    }

    /// Calls such a pack something else.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`, or `sticker_pack_not_found`.
    pub async fn rename_album(&self, id: &PackId, name: &str) -> Answer<AlbumView> {
        let path = format!("/private-sticker-packs/{id}");
        self.ask(Method::PATCH, &path, Some(&named(name))).await
    }

    /// Deletes such a pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_not_found`.
    pub async fn delete_album(&self, id: &PackId) -> Answer<()> {
        let path = format!("/private-sticker-packs/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Puts one of the own stickers into such a pack as well.
    ///
    /// # Errors
    ///
    /// `sticker_pack_limit_exceeded`, or `sticker_not_found`.
    pub async fn add_own_to_album(&self, id: &PackId, sticker: &Sticker) -> Answer<PackItem> {
        let body = FromFavorite {
            favorite_id: sticker.id.as_str().to_owned(),
            name: Some(sticker.name.clone()),
        };
        let path = format!("/private-sticker-packs/{id}/items/from-favorite");
        self.ask(Method::POST, &path, Some(&body)).await
    }

    /// Puts a picture into a pack of the library.
    ///
    /// # Errors
    ///
    /// `sticker_pack_limit_exceeded`, `rate_limited`, and what is wrong with the picture.
    pub async fn add_album_item(
        &self,
        id: &PackId,
        name: &str,
        picture: &[u8],
    ) -> Answer<PackItem> {
        let path = format!("/sticker-library/packs/{id}/items");
        self.ask(Method::POST, &path, Some(&upload(name, picture)))
            .await
    }

    /// Calls a sticker of such a pack something else.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`, or `sticker_not_found`.
    pub async fn rename_album_item(
        &self,
        id: &PackId,
        item: &PackItemId,
        name: &str,
    ) -> Answer<PackItem> {
        let path = format!("/sticker-library/packs/{id}/items/{item}");
        self.ask(Method::PATCH, &path, Some(&named(name))).await
    }

    /// Takes a sticker out of such a pack.
    ///
    /// # Errors
    ///
    /// Refused without the right to.
    pub async fn remove_album_item(&self, id: &PackId, item: &PackItemId) -> Answer<()> {
        let path = format!("/sticker-library/packs/{id}/items/{item}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }
}

/// The store.
impl Api {
    /// The packs everybody can have. With words only those that have them in their name or
    /// description.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn browse_packs(&self, words: &str) -> Answer<Vec<StorePack>> {
        let words = words.trim();
        let path = "/sticker-store/packs";
        if words.is_empty() {
            self.get(path).await
        } else {
            self.get(&with(path, "q", words)).await
        }
    }

    /// A pack of the store with its stickers.
    ///
    /// # Errors
    ///
    /// `sticker_pack_not_found`.
    pub async fn store_pack(&self, id: &PackId) -> Answer<StorePack> {
        self.get(&format!("/sticker-store/packs/{id}")).await
    }

    /// Has a pack at hand, or no longer.
    ///
    /// # Errors
    ///
    /// `sticker_pack_not_found`.
    pub async fn install_pack(&self, id: &PackId, is_wanted: bool) -> Answer<()> {
        let method = if is_wanted {
            Method::POST
        } else {
            Method::DELETE
        };
        let path = format!("/sticker-store/packs/{id}/install");
        self.tell(method, &path, None::<&()>).await
    }

    /// The packs one has at hand.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn installed_packs(&self) -> Answer<Vec<StorePack>> {
        self.get("/sticker-store/my-packs").await
    }

    /// The packs one made for the store.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn created_packs(&self) -> Answer<Vec<StorePack>> {
        self.get("/sticker-packs/created").await
    }

    /// Begins a pack for the store.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`.
    pub async fn create_pack(&self, new: &NewPack) -> Answer<PackDraft> {
        self.ask(Method::POST, "/sticker-packs", Some(new)).await
    }

    /// An own pack with the stickers of the version that is worked on.
    ///
    /// # Errors
    ///
    /// `sticker_pack_not_found`.
    pub async fn pack_to_edit(&self, id: &PackId) -> Answer<StorePack> {
        self.get(&format!("/sticker-packs/{id}")).await
    }

    /// Calls an own pack something else.
    ///
    /// # Errors
    ///
    /// `sticker_name_invalid`, or `sticker_pack_invalid_state` while admins look at it.
    pub async fn change_pack(&self, id: &PackId, change: &PackChange) -> Answer<()> {
        let path = format!("/sticker-packs/{id}");
        self.tell(Method::PATCH, &path, Some(change)).await
    }

    /// Deletes an own pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_not_found`.
    pub async fn delete_pack(&self, id: &PackId) -> Answer<()> {
        let path = format!("/sticker-packs/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Puts a picture into an own pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_limit_exceeded`, `sticker_pack_invalid_state`, `rate_limited`, and
    /// what is wrong with the picture.
    pub async fn add_pack_item(&self, id: &PackId, name: &str, picture: &[u8]) -> Answer<PackItem> {
        let path = format!("/sticker-packs/{id}/items");
        self.ask(Method::POST, &path, Some(&upload(name, picture)))
            .await
    }

    /// Takes a sticker out of an own pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_invalid_state`.
    pub async fn remove_pack_item(&self, id: &PackId, item: &PackItemId) -> Answer<()> {
        let path = format!("/sticker-packs/{id}/items/{item}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Asks admins to let everybody have an own pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_invalid_state`, also for one without stickers.
    pub async fn submit_pack(&self, id: &PackId) -> Answer<NewStatus> {
        let path = format!("/sticker-packs/{id}/submit");
        self.ask(Method::POST, &path, None::<&()>).await
    }

    /// Begins another version of a pack that is out there.
    ///
    /// # Errors
    ///
    /// `sticker_pack_invalid_state`.
    pub async fn start_pack_version(&self, id: &PackId) -> Answer<PackDraft> {
        let path = format!("/sticker-packs/{id}/new-version");
        self.ask(Method::POST, &path, None::<&()>).await
    }
}

/// What admins do with packs of the store.
impl Api {
    /// The packs that wait for an admin.
    ///
    /// # Errors
    ///
    /// `forbidden` for everybody else.
    pub async fn packs_to_review(&self) -> Answer<Vec<StorePack>> {
        self.get("/admin/sticker-packs/reviews").await
    }

    /// Lets everybody have a pack.
    ///
    /// # Errors
    ///
    /// `sticker_pack_invalid_state` if somebody was faster.
    pub async fn approve_pack(&self, id: &PackId) -> Answer<NewStatus> {
        let path = format!("/admin/sticker-packs/{id}/approve");
        self.ask(Method::POST, &path, None::<&()>).await
    }

    /// Sends a pack back to whoever made it. `why` is what they read.
    ///
    /// # Errors
    ///
    /// `sticker_pack_invalid_state` if somebody was faster.
    pub async fn reject_pack(&self, id: &PackId, why: Option<&str>) -> Answer<NewStatus> {
        let rejection = Rejection {
            review_notes: why.map(str::to_owned),
        };
        let path = format!("/admin/sticker-packs/{id}/reject");
        self.ask(Method::POST, &path, Some(&rejection)).await
    }
}

fn named(name: &str) -> Name {
    Name {
        name: name.to_owned(),
    }
}
