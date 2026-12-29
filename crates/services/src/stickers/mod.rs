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

pub(crate) use token::asset_in;
pub use veyvox_domain::stickers::{PackId, PackItemId, PackStatus, Scope};
pub use veyvox_protocol::stickers::{
    AlbumView, Favorite, Library, NewAlbum, NewPack, PackChange, PackDraft, PackFilter, PackItem,
    PackSearch, SpaceAlbum, Sticker, StickerUpload, StorePack,
};
