//! Stickers somebody has at hand: their own, private packs, those of spaces, and packs of
//! the store.

mod album;
mod grid;
mod own;
mod rename;
mod shelf;
mod tabs;
mod upload;

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_domain::stickers::MAX_OWN_STICKERS;

use self::{
    album::Album,
    own::{Favorites, Own},
    rename::Rename,
    shelf::{Form, Place, use_shelf},
    tabs::Tabs,
    upload::Upload,
};
use crate::{layout::use_layout, stickers::StoreWindow, texts::use_texts};

/// Chooses a sticker, as it is written in a message. Whoever `can_manage` them does that
/// here too.
#[component]
pub(super) fn StickerPicker(onpick: Callback<String>, can_manage: bool) -> Element {
    let texts = use_texts();
    let shelf = use_shelf();
    let mut is_in_store = use_signal(|| false);
    let mut root = use_signal(|| None::<Rc<MountedData>>);
    use_effect(move || {
        // A form that goes takes the focus with it, and the keys would go elsewhere.
        if shelf.form.read().is_none()
            && let Some(root) = root.peek().clone()
        {
            spawn(async move {
                // Fails only if it is gone already.
                let _ = root.set_focus(true).await;
            });
        }
    });

    let place = shelf.place.read().clone();
    let is_pocket = use_layout().is_pocket();
    rsx! {
        div {
            class: "flex flex-col min-h-0 text-txt-primary outline-none",
            class: if is_pocket { "w-full flex-1" } else { "w-[352px] max-w-[calc(100vw-24px)] h-[456px]" },
            tabindex: "-1",
            onmounted: move |event| root.set(Some(event.data())),
            onkeydown: move |event| {
                // Escape closes a form first, and what is around it only without one.
                if event.key() != Key::Named(NamedKey::Escape) || shelf.leave_form() {
                    event.stop_propagation();
                }
            },
            match shelf.form.read().clone() {
                Some(Form::Upload) => rsx! {
                    Upload {
                        room: MAX_OWN_STICKERS.saturating_sub(shelf.own.read().len()),
                        is_busy: shelf.is_busy,
                        onadd: move |(added, is_done)| shelf.add(added, is_done),
                        onclose: move |()| shelf.close_form(),
                    }
                },
                Some(Form::Rename(sticker)) => rsx! {
                    Rename {
                        sticker,
                        is_busy: shelf.is_busy,
                        onrename: move |sticker| shelf.renamed(&sticker),
                        onclose: move |()| shelf.close_form(),
                    }
                },
                None => rsx! {
                    match place {
                        Place::Own => rsx! {
                            Own { shelf, can_manage, onpick }
                        },
                        Place::Favorites => rsx! {
                            Favorites { shelf, onpick }
                        },
                        place => rsx! {
                            Album { shelf, place, onpick }
                        },
                    }
                    div { class: "shrink-0 border-t border-border-soft px-4 py-2.5 text-[11px] text-txt-tertiary",
                        {texts.get("chat:stickers.limits")}
                    }
                    Tabs { shelf, can_manage, onstore: move |()| is_in_store.set(true) }
                },
            }
            if is_in_store() {
                StoreWindow {
                    onchange: move |()| shelf.load_installed(),
                    onclose: move |()| is_in_store.set(false),
                }
            }
        }
    }
}
