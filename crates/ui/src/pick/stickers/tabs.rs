use std::rc::Rc;

use dioxus::{
    html::geometry::{PixelsVector2D, WheelDelta},
    prelude::*,
};
use veyvox_protocol::stickers::{PackItem, StorePack};

use super::shelf::{Place, Shelf};
use crate::{
    parts::{Drawn, initial},
    stickers::{HEART, small, small_of},
    texts::use_texts,
};

const BAG: &str = "M6 2L3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4zM3 6h18M16 10a4 4 0 0 1-8 0";

/// A pack somebody can switch to.
#[derive(Debug, Clone, PartialEq)]
struct Tab {
    place: Place,
    name: String,
    picture: Option<String>,
}

fn first(items: &[PackItem]) -> Option<String> {
    items.first().map(|item| small(&item.token))
}

fn cover(pack: &StorePack) -> Option<String> {
    let cover = pack.cover_url.as_deref().map(small_of);
    cover.or_else(|| first(pack.items.as_deref().unwrap_or_default()))
}

/// All packs, those of the library before those of the store.
fn tabs(shelf: &Shelf) -> Vec<Tab> {
    let library = shelf.library.read();
    let private = library.iter().flat_map(|library| &library.private_packs);
    let private = private.map(|pack| Tab {
        place: Place::Private(pack.id.clone()),
        name: pack.name.clone(),
        picture: first(&pack.items),
    });
    let spaces = library.iter().flat_map(|library| &library.spaces);
    let spaces = spaces.filter_map(|space| {
        let pack = space.pack.as_ref()?;
        Some(Tab {
            place: Place::Space(space.space_id),
            name: pack.name.clone(),
            picture: first(&pack.items),
        })
    });
    let installed = shelf.installed.read();
    let installed = installed.iter().map(|pack| Tab {
        place: Place::Store(pack.id.clone()),
        name: pack.name.clone(),
        picture: cover(pack),
    });
    private.chain(spaces).chain(installed).collect()
}

/// How far one line of the wheel goes, in pixels.
const LINE: f64 = 40.0;

/// How far a wheel moves something that is wider than its place. Most have only one wheel.
fn sideways(delta: WheelDelta) -> f64 {
    let (x, y, unit) = match delta {
        WheelDelta::Pixels(delta) => (delta.x, delta.y, 1.0),
        WheelDelta::Lines(delta) => (delta.x, delta.y, LINE),
        // There is never more than a page of it.
        WheelDelta::Pages(delta) => (delta.x, delta.y, LINE),
    };
    if x == 0.0 { y * unit } else { x * unit }
}

/// Goes to other stickers, and to the store.
#[component]
pub(super) fn Tabs(shelf: Shelf, can_manage: bool, onstore: Callback<()>) -> Element {
    let texts = use_texts();
    let mut place = shelf.place;
    let mut strip = use_signal(|| None::<Rc<MountedData>>);
    let mut left = use_signal(|| 0.0);
    let has_favorites = shelf
        .library
        .read()
        .as_ref()
        .is_some_and(|library| !library.favorites.is_empty());
    rsx! {
        div { class: "shrink-0 flex items-center justify-between border-t border-border-soft px-3 py-1.5 bg-surface-base/50",
            div { class: "flex-1 min-w-0 flex items-center gap-1.5 overflow-x-auto scrollbar-none py-0.5 px-1",
                onmounted: move |event| strip.set(Some(event.data())),
                onscroll: move |event| left.set(event.scroll_left()),
                onwheel: move |event| {
                    event.prevent_default();
                    event.stop_propagation();
                    let strip = strip.peek().clone();
                    let to = (*left.peek() + sideways(event.delta())).max(0.0);
                    async move {
                        if let Some(strip) = strip {
                            let to = PixelsVector2D::new(to, 0.0);
                            // It is gone with the picker.
                            let _ = strip.scroll(to, ScrollBehavior::Instant).await;
                        }
                    }
                },
                IconTab {
                    name: texts.get("chat:stickers.title"),
                    is_open: *place.read() == Place::Own,
                    color: "text-accent-primary",
                    onclick: move |()| place.set(Place::Own),
                    Drawn { shape: HEART, size: 15 }
                }
                if has_favorites {
                    IconTab {
                        name: texts.get("chat:stickers.favoritesTitle"),
                        is_open: *place.read() == Place::Favorites,
                        color: "text-accent-amber",
                        onclick: move |()| place.set(Place::Favorites),
                        "★"
                    }
                }
                for tab in tabs(&shelf) {
                    PackTab {
                        key: "{tab.place:?}",
                        is_open: *place.read() == tab.place,
                        tab,
                        onclick: move |to| place.set(to),
                    }
                }
            }
            if can_manage {
                button {
                    r#type: "button",
                    title: texts.get("chat:stickers.store"),
                    "aria-label": texts.get("chat:stickers.store"),
                    class: "flex h-7 px-2 items-center gap-1.5 rounded-lg text-xs font-medium text-accent-primary hover:bg-accent-primary/10 transition-colors shrink-0 ml-1 touch:h-10",
                    onclick: move |_| onstore.call(()),
                    Drawn { shape: BAG, size: 13 }
                    span { {texts.get("chat:stickers.store")} }
                }
            }
        }
    }
}

#[component]
fn IconTab(
    name: String,
    is_open: bool,
    /// Its colour while it is open.
    color: &'static str,
    onclick: Callback<()>,
    children: Element,
) -> Element {
    let look = if is_open {
        format!("bg-interactive-active {color} shadow-sm")
    } else {
        "text-txt-tertiary hover:bg-interactive-hover hover:text-txt-primary".to_owned()
    };
    rsx! {
        button {
            r#type: "button",
            title: "{name}",
            "aria-label": "{name}",
            class: "shrink-0 flex h-7 w-7 items-center justify-center rounded-lg text-sm transition-colors {look} touch:h-10 touch:w-10",
            onclick: move |_| onclick.call(()),
            {children}
        }
    }
}

#[component]
fn PackTab(tab: Tab, is_open: bool, onclick: Callback<Place>) -> Element {
    let Tab {
        place,
        name,
        picture,
    } = tab;
    rsx! {
        button {
            r#type: "button",
            title: "{name}",
            "aria-label": "{name}",
            class: "shrink-0 flex h-7 w-7 items-center justify-center rounded-lg overflow-hidden transition-colors touch:h-10 touch:w-10",
            class: if is_open {
                "bg-interactive-active ring-1 ring-inset ring-accent-primary text-txt-primary"
            } else {
                "opacity-70 hover:opacity-100 hover:bg-interactive-hover"
            },
            onclick: move |_| onclick.call(place.clone()),
            if let Some(picture) = picture {
                img { src: picture, alt: "{name}", class: "h-5 w-5 object-contain" }
            } else {
                span { class: "text-[11px] font-bold", {initial(&name)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_that_only_goes_down_moves_sideways() {
        assert!((sideways(WheelDelta::lines(0.0, 2.0, 0.0)) - 80.0).abs() < f64::EPSILON);
        assert!((sideways(WheelDelta::pixels(-7.0, 2.0, 0.0)) + 7.0).abs() < f64::EPSILON);
    }
}
