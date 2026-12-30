use dioxus::prelude::*;
use veyvox_protocol::stickers::Sticker;

use super::{
    grid::{Expected, Grid, NothingFound},
    shelf::{Form, Shelf, found},
};
use crate::{
    parts::Drawn,
    stickers::{Search, amount},
    texts::use_texts,
};

/// A tile with a face on it, whose corner folds over.
const STICKER: &str = "M20 13V7a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v9a4 4 0 0 0 4 4h6Zm-7 7v-3a4 4 0 0 1 4-4h3M7.5 12a4 4 0 0 0 5 2M8 8h.01M15 8h.01";

/// The own stickers, and what is done with them.
#[component]
pub(super) fn Own(shelf: Shelf, can_manage: bool, onpick: Callback<String>) -> Element {
    let texts = use_texts();
    let has = shelf.own.read().len();
    let is_loading = (shelf.is_loading)();
    let is_managing = (shelf.is_managing)();
    let is_full = shelf.is_full();
    let problem = shelf.problem.read().clone();
    rsx! {
        div { class: "flex shrink-0 items-center justify-between gap-2 px-4 pt-3 pb-2",
            h3 { class: "text-sm font-semibold",
                {texts.get("chat:stickers.title")}
                " "
                if !is_loading {
                    span { class: "ml-1 text-xs font-normal text-txt-tertiary", "{has}" }
                }
            }
            if can_manage {
                Actions { shelf, has_some: has > 0, is_full }
            }
        }
        if can_manage {
            p { class: "px-4 pb-3 text-xs text-txt-tertiary",
                {
                    texts.get(if is_managing {
                        "chat:stickers.manageHint"
                    } else if is_full {
                        "chat:stickers.full"
                    } else {
                        "chat:stickers.collectionHint"
                    })
                }
            }
        }
        if has > 0 {
            Search { words: shelf.words }
        }
        if !problem.is_empty() {
            p {
                role: "alert",
                class: "mx-4 mb-3 rounded-lg bg-accent-rose/10 px-3 py-2 text-xs text-txt-danger",
                {problem.clone()}
            }
        }
        if (shelf.is_saved)() {
            p { role: "status", class: "mx-4 mb-2 text-xs text-txt-positive",
                {texts.get("chat:stickers.saved")}
            }
        }
        if is_loading {
            Expected {}
        } else if has == 0 {
            div { class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin px-3 pb-3",
                if problem.is_empty() {
                    Empty { shelf, can_manage }
                }
            }
        } else {
            Shown { shelf, stickers: found(&*shelf.own.read(), &shelf.words.read()), onpick }
        }
    }
}

/// The own stickers as the library has them, which is how other packs look.
#[component]
pub(super) fn Favorites(shelf: Shelf, onpick: Callback<String>) -> Element {
    let texts = use_texts();
    let stickers: Vec<Sticker> = shelf
        .library
        .read()
        .iter()
        .flat_map(|library| &library.favorites)
        .map(|favorite| favorite.sticker.clone())
        .collect();
    rsx! {
        div { class: "flex shrink-0 items-center gap-2.5 px-4 pb-2 pt-3",
            span { class: "flex h-8 w-8 items-center justify-center rounded-[11px] bg-accent-amber/15 text-base text-accent-amber",
                "★"
            }
            div { class: "min-w-0",
                h3 { class: "truncate text-sm font-semibold", {texts.get("chat:stickers.favoritesTitle")} }
                p { class: "text-xs text-txt-tertiary",
                    {texts.count("chat:stickers.stickersCount", amount(stickers.len()))}
                }
            }
        }
        Shown { shelf, stickers, onpick }
    }
}

#[component]
fn Shown(shelf: Shelf, stickers: Vec<Sticker>, onpick: Callback<String>) -> Element {
    if stickers.is_empty() {
        return rsx! {
            NothingFound {}
        };
    }
    rsx! {
        Grid {
            stickers,
            is_managing: (shelf.is_managing)(),
            removing: shelf.removing.read().clone(),
            onpick,
            onrename: move |sticker| shelf.open(Form::Rename(sticker)),
            onremove: move |id| shelf.remove(id),
        }
    }
}

#[component]
fn Actions(shelf: Shelf, has_some: bool, is_full: bool) -> Element {
    let texts = use_texts();
    let mut is_managing = shelf.is_managing;
    let is_removing = shelf.removing.read().is_some();
    let is_off = (shelf.is_loading)() || is_removing || is_full;
    rsx! {
        div { class: "flex items-center gap-1",
            if has_some {
                button {
                    r#type: "button",
                    disabled: is_removing,
                    "aria-pressed": "{is_managing}",
                    class: "sticker-secondary-button",
                    onclick: move |_| {
                        if !is_removing {
                            is_managing.toggle();
                        }
                    },
                    {
                        texts.get(if is_managing() { "chat:stickers.done" } else { "chat:stickers.manage" })
                    }
                }
            }
            button {
                r#type: "button",
                disabled: is_off,
                class: "sticker-primary-button",
                onclick: move |_| {
                    if !is_off {
                        shelf.open(Form::Upload);
                    }
                },
                span { "aria-hidden": "true", class: "text-lg leading-none", "+" }
                {texts.get("chat:stickers.upload")}
            }
        }
    }
}

#[component]
fn Empty(shelf: Shelf, can_manage: bool) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex h-full min-h-48 flex-col items-center justify-center gap-3 text-center px-5",
            span { class: "flex h-16 w-16 items-center justify-center rounded-2xl bg-accent-primary/10 text-accent-primary",
                Drawn { shape: STICKER, size: 34, line: 1.4 }
            }
            p { class: "text-sm font-medium", {texts.get("chat:stickers.empty")} }
            p { class: "text-xs leading-5 text-txt-tertiary", {texts.get("chat:stickers.emptyHint")} }
            if can_manage {
                button {
                    r#type: "button",
                    class: "sticker-secondary-button",
                    onclick: move |_| shelf.open(Form::Upload),
                    {texts.get("chat:stickers.chooseImage")}
                }
            }
        }
    }
}
