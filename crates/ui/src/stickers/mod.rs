//! What everything with stickers needs: the pickers, the windows about them, and the menus
//! of messages.

mod album;
mod buttons;
mod chosen;
mod collect;
mod name;
mod size;
mod store;

use veyvox_protocol::sticker_address;

pub(crate) use self::{
    album::{AddButton, AlbumDesk, AlbumItems, AlbumNews, AlbumTitle, LineForm, use_album_desk},
    buttons::{CROSS, CloseButton, HEART, Loupe, PENCIL, PICTURE, PLUS, Search},
    chosen::{Chosen, Unfit, check, choose_one, name_of, prepare},
    collect::{Collector, use_collector},
    name::{NameField, bad_name, cut},
    size::use_max_size,
    store::StoreWindow,
};

/// Where the picture of a sticker is, as it is written in a message.
pub(crate) fn large(token: &str) -> String {
    sticker_address(token).unwrap_or_default().to_owned()
}

/// Where a small one that does not move is.
pub(crate) fn small(token: &str) -> String {
    sticker_address(token).map_or_default(small_of)
}

/// The small picture for the address of a large one.
pub(crate) fn small_of(address: &str) -> String {
    format!("{address}?preview=1")
}

/// How many stickers a list has, as it is counted for people.
pub(crate) fn amount(items: usize) -> u64 {
    items as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sticker_has_a_large_and_a_small_picture() {
        let address = format!(
            "https://example.com/api/stickers/assets/{}.webp",
            "a".repeat(64)
        );
        let token = format!("sticker:{address}");

        assert_eq!(large(&token), address);
        assert_eq!(small(&token), format!("{address}?preview=1"));
        assert_eq!(small("cat"), "");
    }
}
