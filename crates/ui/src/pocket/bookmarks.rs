use dioxus::prelude::*;

use super::Header;
use crate::{texts::use_texts, windows::BookmarkList};

#[component]
pub(super) fn BookmarksScreen() -> Element {
    let texts = use_texts();
    rsx! {
        Header { title: texts.get("bookmarks:title") }
        div { class: "flex-1 min-h-0 overflow-y-auto",
            // The message opens above this screen, and going back leads here again.
            BookmarkList { onleave: |()| {} }
        }
    }
}
