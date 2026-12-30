use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::stickers::{AlbumView, SpaceAlbum};

use crate::{
    stickers::{AddButton, AlbumDesk, AlbumItems, AlbumTitle, use_album_desk},
    texts::use_texts,
};

/// The one pack of a space, which all members can choose from.
#[component]
pub(super) fn Stickers(space: SpaceId) -> Element {
    let texts = use_texts();
    let desk = use_album_desk();
    let library = desk.library.read();
    let found = library
        .as_ref()
        .and_then(|library| library.spaces.iter().find(|it| it.space_id == space));
    rsx! {
        section { class: "space-y-5",
            AlbumTitle {
                desk,
                title: texts.get("spaces:stickers.title"),
                description: texts.get("spaces:stickers.description"),
            }
            match found {
                // Nobody knows yet.
                None if library.is_none() => rsx! {
                    p { class: "text-sm text-txt-tertiary", {texts.get("common:states.loading")} }
                },
                Some(SpaceAlbum { pack: Some(album), .. }) => rsx! {
                    Album { desk, album: album.clone() }
                },
                other => rsx! {
                    Missing { desk, space, can_create: other.is_some_and(|it| it.can_create) }
                },
            }
        }
    }
}

#[component]
fn Missing(desk: AlbumDesk, space: SpaceId, can_create: bool) -> Element {
    let texts = use_texts();
    let is_busy = (desk.is_busy)();
    rsx! {
        div { class: "rounded-xl border border-border-soft bg-surface-elevated/50 p-5 text-center",
            p { class: "text-sm text-txt-secondary", {texts.get("spaces:stickers.empty")} }
            if can_create {
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "sticker-primary-button mt-3",
                    onclick: move |_| {
                        desk.change(async move |api| api.open_space_album(space).await, |_| {});
                    },
                    {texts.get("spaces:stickers.create")}
                }
            }
        }
    }
}

#[component]
fn Album(desk: AlbumDesk, album: ReadSignal<AlbumView>) -> Element {
    let texts = use_texts();
    let shown = album.read();
    rsx! {
        div { class: "rounded-xl border border-border-soft bg-surface-elevated/50 p-4",
            div { class: "flex flex-wrap items-center justify-between gap-3",
                div {
                    h3 { class: "text-sm font-semibold text-txt-primary", {shown.name.clone()} }
                    p { class: "text-xs text-txt-tertiary", "{shown.item_count}/{shown.item_limit}" }
                }
                if shown.can_add || shown.can_manage {
                    AddButton { desk, album, name: texts.get("spaces:stickers.add") }
                }
            }
            AlbumItems { desk, album }
        }
    }
}
