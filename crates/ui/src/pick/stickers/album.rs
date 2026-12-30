use dioxus::prelude::*;

use super::{
    grid::{Expected, PackGrid},
    shelf::{Opened, Place, Shelf},
};
use crate::{account::use_api, stickers::amount, texts::use_texts};

/// The stickers of a pack.
#[component]
pub(super) fn Album(shelf: Shelf, place: ReadSignal<Place>, onpick: Callback<String>) -> Element {
    let texts = use_texts();
    let api = use_api();
    // Those of the store are asked for when somebody opens them.
    let stored = use_resource(move || async move {
        let Place::Store(id) = place() else {
            return None;
        };
        let api = api()?;
        api.store_pack(&id).await.ok().map(Opened::store)
    });
    let opened = match (&*place.read(), &*stored.read()) {
        (Place::Store(_), None) => {
            return rsx! {
                div { class: "h-3 shrink-0" }
                Expected {}
            };
        }
        (Place::Store(_), Some(pack)) => pack.clone(),
        (place, _) => {
            let library = shelf.library.read();
            library.as_ref().and_then(|it| Opened::of(it, place))
        }
    };
    let without = match &*place.read() {
        Place::Space(id) if opened.is_none() => {
            let library = shelf.library.read();
            let space = library
                .as_ref()
                .and_then(|it| it.spaces.iter().find(|space| space.space_id == *id));
            space.map(|space| space.name.clone())
        }
        _ => None,
    };
    if let Some(name) = without {
        return rsx! {
            div { class: "flex-1 flex flex-col items-center justify-center gap-2 p-4 text-center",
                p { class: "text-sm font-medium", {name} }
                p { class: "text-xs text-txt-tertiary", {texts.get("chat:stickers.serverEmpty")} }
                p { class: "max-w-56 text-xs leading-5 text-txt-tertiary", {texts.get("chat:stickers.serverEmptyHint")} }
            }
        };
    }
    let Some(Opened { name, space, items }) = opened else {
        return rsx! {
            div { class: "flex-1 flex items-center justify-center p-4",
                p { class: "text-xs text-txt-tertiary", {texts.get("chat:stickers.empty")} }
            }
        };
    };
    let whose = space.unwrap_or_else(|| texts.get("chat:stickers.packs"));
    let count = texts.count("chat:stickers.stickersCount", amount(items.len()));
    rsx! {
        div { class: "flex shrink-0 items-center gap-2.5 px-4 pb-2 pt-3",
            div { class: "min-w-0",
                h3 { class: "truncate text-sm font-semibold", {name} }
                p { class: "truncate text-xs text-txt-tertiary", "{whose} · {count}" }
            }
        }
        PackGrid { items, onpick }
    }
}
