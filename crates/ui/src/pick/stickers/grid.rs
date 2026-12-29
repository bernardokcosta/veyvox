use dioxus::prelude::*;
use veyvox_domain::stickers::AssetId;
use veyvox_protocol::stickers::{PackItem, Sticker};

use crate::{
    parts::Drawn,
    stickers::{CROSS, PENCIL, small},
    texts::use_texts,
};

const LIST: &str = "flex-1 min-h-0 overflow-y-auto scrollbar-thin px-3 pb-3";

/// The own stickers. A click chooses one. Who manages them can rename and remove them
/// instead, so that nobody does that by accident.
#[component]
pub(super) fn Grid(
    stickers: Vec<Sticker>,
    is_managing: bool,
    #[props(!optional)] removing: Option<AssetId>,
    onpick: Callback<String>,
    onrename: Callback<Sticker>,
    onremove: Callback<AssetId>,
) -> Element {
    let is_waiting = removing.is_some();
    rsx! {
        div { class: LIST,
            div { class: "grid grid-cols-4 gap-1.5",
                for sticker in stickers {
                    div {
                        key: "{sticker.id.as_str()}",
                        class: "group relative min-w-0 rounded-xl hover:bg-interactive-hover transition-colors",
                        Tile {
                            name: sticker.name.clone(),
                            token: sticker.token.clone(),
                            is_off: is_managing || is_waiting,
                            onpick,
                        }
                        if is_managing {
                            Tools {
                                is_waiting,
                                is_going: removing.as_ref() == Some(&sticker.id),
                                sticker,
                                onrename,
                                onremove,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The stickers of a pack.
#[component]
pub(super) fn PackGrid(items: Vec<PackItem>, onpick: Callback<String>) -> Element {
    rsx! {
        div { class: LIST,
            div { class: "grid grid-cols-4 gap-1.5",
                for item in items {
                    Tile {
                        key: "{item.id}",
                        name: item.name,
                        token: item.token,
                        onpick,
                    }
                }
            }
        }
    }
}

/// Says that no name has the words in it.
#[component]
pub(super) fn NothingFound() -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex-1 min-h-0 px-3 pb-3",
            p {
                role: "status",
                class: "flex h-40 items-center justify-center px-4 text-center text-xs text-txt-tertiary",
                {texts.get("chat:stickers.noResults")}
            }
        }
    }
}

/// Stands where stickers will be.
#[component]
pub(super) fn Expected() -> Element {
    const TILES: usize = 12;

    let texts = use_texts();
    rsx! {
        div { class: LIST,
            div {
                role: "status",
                "aria-label": texts.get("chat:stickers.loading"),
                class: "grid grid-cols-4 gap-2",
                for tile in 0..TILES {
                    div {
                        key: "{tile}",
                        class: "aspect-square rounded-xl bg-interactive-hover animate-pulse",
                    }
                }
            }
        }
    }
}

#[component]
fn Tile(
    name: String,
    token: String,
    #[props(default)] is_off: bool,
    onpick: Callback<String>,
) -> Element {
    let picture = small(&token);
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            title: "{name}",
            "aria-label": "{name}",
            class: "sticker-tile w-full p-2",
            onclick: move |_| {
                if !is_off {
                    onpick.call(token.clone());
                }
            },
            img {
                src: picture,
                alt: "{name}",
                class: "aspect-square w-full object-contain transition-transform group-hover:scale-105",
            }
            span { class: "mt-1 block truncate text-[10px] text-txt-tertiary", {name.clone()} }
        }
    }
}

/// What can be done with an own sticker, on its tile.
#[component]
fn Tools(
    sticker: Sticker,
    /// One of them is being removed.
    is_waiting: bool,
    /// It is this one.
    is_going: bool,
    onrename: Callback<Sticker>,
    onremove: Callback<AssetId>,
) -> Element {
    let texts = use_texts();
    let name = |key| texts.fill(key, &[("name", &sticker.name)]);
    let (rename, remove) = (
        name("chat:stickers.renameNamed"),
        name("chat:stickers.removeNamed"),
    );
    let id = sticker.id.clone();
    rsx! {
        button {
            r#type: "button",
            disabled: is_waiting,
            "aria-label": rename,
            class: "sticker-edit-button",
            onclick: move |_| {
                if !is_waiting {
                    onrename.call(sticker.clone());
                }
            },
            Drawn { shape: PENCIL, size: 12 }
        }
        button {
            r#type: "button",
            disabled: is_waiting,
            "aria-label": remove,
            class: "sticker-remove-button",
            onclick: move |_| {
                if !is_waiting {
                    onremove.call(id.clone());
                }
            },
            if is_going {
                span { class: "sticker-spinner" }
            } else {
                Drawn { shape: CROSS, size: 12 }
            }
        }
    }
}
