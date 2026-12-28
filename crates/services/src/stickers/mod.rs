//! Stickers: pictures somebody sends instead of words.
//!
//! Everybody has a [`collection`] of their own. [`packs`] hold more of them: private
//! ones and one for each space are in the [`library`], those for everybody in the
//! [`store`], where admins [`review`] them first.

mod collection;
mod library;
mod names;
mod packs;
mod pictures;
mod review;
mod store;
mod token;

pub use self::{
    collection::{Favorite, Sticker},
    library::{AlbumView, Library, NewAlbum, SpaceAlbum},
    packs::{PackId, PackItem, PackItemId, PackStatus, Scope},
    pictures::StickerUpload,
    review::PackFilter,
    store::{NewPack, PackChange, PackDraft, PackSearch, StorePack},
};
pub(crate) use token::asset_in;
