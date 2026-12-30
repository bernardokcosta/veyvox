use dioxus::prelude::*;
use veyvox_domain::stickers::PackId;
use veyvox_protocol::stickers::{Favorite, Sticker};

use super::BOX;
use crate::{
    stickers::{AlbumDesk, LineForm, small},
    texts::use_texts,
};

/// The own stickers. Each can be put into the open pack as well.
#[component]
pub(super) fn Favorites(
    desk: AlbumDesk,
    stickers: Vec<Favorite>,
    #[props(!optional)] open: ReadSignal<Option<PackId>>,
) -> Element {
    let texts = use_texts();
    let mut adding = use_signal(|| None::<Sticker>);
    let is_none = stickers.is_empty();
    let has_album = open.read().is_some();
    let add = move |sticker: Sticker| {
        let Some(album) = open.peek().clone() else {
            return;
        };
        desk.change(
            async move |api| api.add_own_to_album(&album, &sticker).await,
            move |_| adding.set(None),
        );
    };
    rsx! {
        div { class: BOX,
            h3 { class: "text-sm font-semibold text-txt-primary", {texts.get("settings:stickers.favorites")} }
            p { class: "mt-1 text-xs text-txt-tertiary", {texts.get("settings:stickers.favoritesHint")} }
            for sticker in adding().filter(|_| has_album) {
                LineForm {
                    key: "{sticker.id.as_str()}",
                    class: "mt-3 flex flex-wrap items-center gap-2 rounded-lg border border-border-soft bg-surface-base/50 p-2",
                    first_name: sticker.name.clone(),
                    label: texts.get("settings:stickers.itemName"),
                    does: texts.get("chat:stickers.addMore"),
                    is_busy: (desk.is_busy)(),
                    onsubmit: move |name| add(Sticker { name, ..sticker.clone() }),
                    onclose: move |()| adding.set(None),
                }
            }
            div { class: "mt-3 grid grid-cols-8 gap-2",
                for Favorite { sticker , .. } in stickers {
                    Tile {
                        key: "{sticker.id.as_str()}",
                        desk,
                        sticker,
                        can_add: has_album,
                        onadd: move |sticker| adding.set(Some(sticker)),
                    }
                }
            }
            if is_none {
                p { class: "mt-2 text-xs text-txt-tertiary", {texts.get("settings:stickers.noFavorites")} }
            }
        }
    }
}

#[component]
fn Tile(
    desk: AlbumDesk,
    sticker: ReadSignal<Sticker>,
    can_add: bool,
    onadd: Callback<Sticker>,
) -> Element {
    let texts = use_texts();
    let shown = sticker.read();
    let (add, remove) = (
        texts.get("settings:stickers.itemName"),
        texts.get("chat:stickers.remove"),
    );
    rsx! {
        div {
            title: "{shown.name}",
            class: "group relative aspect-square rounded-lg bg-surface-base p-1.5",
            img {
                src: small(&shown.token),
                alt: "{shown.name}",
                class: "h-full w-full object-contain",
            }
            div { class: "absolute inset-x-1 bottom-1 flex gap-1 opacity-0 group-hover:opacity-100 touch:opacity-100",
                button {
                    r#type: "button",
                    disabled: !can_add,
                    "aria-label": "{add}: {shown.name}",
                    class: "min-w-0 flex-1 truncate rounded bg-accent-primary text-surface-base text-ui-micro disabled:opacity-40",
                    onclick: move |_| {
                        if can_add {
                            onadd.call(sticker.peek().clone());
                        }
                    },
                    "+"
                }
                button {
                    r#type: "button",
                    "aria-label": "{remove}: {shown.name}",
                    class: "rounded bg-surface-overlay px-1 py-0.5 text-ui-micro text-accent-rose touch:min-h-10",
                    onclick: move |_| {
                        let id = sticker.peek().id.clone();
                        desk.change(async move |api| api.drop_sticker(&id).await, |()| {});
                    },
                    "×"
                }
            }
        }
    }
}
