//! The own stickers and private packs. Those of the store are in its own window, and that
//! of a space in the settings of the space.

mod album;
mod favorites;

use dioxus::prelude::*;
use veyvox_domain::stickers::{PackId, STICKER_NAME_MAX, sticker_name};
use veyvox_protocol::stickers::{AlbumView, NewAlbum};

use self::{album::Album, favorites::Favorites};
use crate::{
    stickers::{AlbumDesk, AlbumTitle, NameField, use_album_desk},
    texts::use_texts,
};

const BOX: &str = "rounded-xl border border-border-soft bg-surface-elevated/50 p-4";

/// The pack that is open: the chosen one, or the first if that is gone.
fn opened<'a>(albums: &'a [AlbumView], chosen: Option<&PackId>) -> Option<&'a AlbumView> {
    let chosen = albums.iter().find(|album| Some(&album.id) == chosen);
    chosen.or(albums.first())
}

/// The own stickers and packs.
#[component]
pub(super) fn Stickers() -> Element {
    let texts = use_texts();
    let desk = use_album_desk();
    let chosen = use_signal(|| None::<PackId>);
    let library = desk.library.read();
    let title = rsx! {
        AlbumTitle {
            desk,
            title: texts.get("settings:stickers.title"),
            description: texts.get("settings:stickers.description"),
        }
    };
    let Some(library) = library.as_ref() else {
        return rsx! {
            section { class: "space-y-5",
                {title}
                p { class: "text-sm text-txt-tertiary", {texts.get("common:states.loading")} }
            }
        };
    };
    let open = opened(&library.private_packs, chosen.read().as_ref()).cloned();
    rsx! {
        section { class: "space-y-5",
            {title}
            Albums {
                desk,
                albums: library.private_packs.clone(),
                open: open.as_ref().map(|album| album.id.clone()),
                chosen,
            }
            for album in open.clone() {
                Album { key: "{album.id}", desk, album }
            }
            Favorites {
                desk,
                stickers: library.favorites.clone(),
                open: open.map(|album| album.id),
            }
        }
    }
}

/// All private packs, and a line to make another one.
#[component]
fn Albums(
    desk: AlbumDesk,
    albums: Vec<AlbumView>,
    #[props(!optional)] open: Option<PackId>,
    chosen: Signal<Option<PackId>>,
) -> Element {
    let texts = use_texts();
    let mut chosen = chosen;
    let mut name = use_signal(String::new);
    let can_create = !(desk.is_busy)() && sticker_name(&name.read()).is_some();
    let create = use_callback(move |()| {
        let Some(wanted) = sticker_name(&name.peek()).map(str::to_owned) else {
            return;
        };
        let new = NewAlbum {
            name: wanted,
            description: None,
        };
        desk.change(
            async move |api| api.create_album(&new).await,
            move |album| {
                name.set(String::new());
                chosen.set(Some(album.id));
            },
        );
    });
    rsx! {
        div { class: BOX,
            h3 { class: "text-sm font-semibold text-txt-primary", {texts.get("settings:stickers.packs")} }
            div { class: "mt-3 flex flex-wrap gap-2",
                for album in albums {
                    button {
                        key: "{album.id}",
                        r#type: "button",
                        "aria-pressed": "{open.as_ref() == Some(&album.id)}",
                        class: "rounded-lg px-3 py-2 text-sm touch:min-h-10",
                        class: if open.as_ref() == Some(&album.id) {
                            "bg-accent-primary text-white"
                        } else {
                            "bg-interactive-hover text-txt-secondary"
                        },
                        onclick: move |_| chosen.set(Some(album.id.clone())),
                        "{album.name} "
                        span { class: "text-xs opacity-70", "{album.item_count}/{album.item_limit}" }
                    }
                }
            }
            div { class: "mt-3 flex gap-2",
                NameField {
                    value: name(),
                    most: STICKER_NAME_MAX,
                    label: texts.get("settings:stickers.newPack"),
                    class: "input-standard min-w-0 flex-1",
                    onchange: move |text| name.set(text),
                    onenter: create,
                }
                button {
                    r#type: "button",
                    disabled: !can_create,
                    class: "sticker-primary-button",
                    onclick: move |_| {
                        if can_create {
                            create.call(());
                        }
                    },
                    {texts.get("settings:stickers.createPack")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn album(id: &str) -> AlbumView {
        serde_json::from_value(json!({
            "id": id, "name": id, "description": null, "scopeType": "user", "spaceId": null,
            "creatorId": null, "creatorName": null, "currentVersion": 1, "status": "active",
            "canManage": true, "canAdd": true, "itemCount": 0, "itemLimit": 30, "items": [],
        }))
        .unwrap()
    }

    #[test]
    fn the_first_pack_is_open_until_somebody_chooses_another_that_is_there() {
        let albums = [album("a"), album("b")];
        let open = |chosen: Option<&str>| {
            let chosen = chosen.map(|id| id.parse().unwrap());
            opened(&albums, chosen.as_ref()).map(|album| album.name.as_str())
        };

        assert_eq!(open(None), Some("a"));
        assert_eq!(open(Some("b")), Some("b"));
        assert_eq!(open(Some("gone")), Some("a"));
        assert_eq!(opened(&[], None), None);
    }
}
