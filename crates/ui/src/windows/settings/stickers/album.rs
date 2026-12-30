use dioxus::prelude::*;
use veyvox_protocol::stickers::AlbumView;

use super::BOX;
use crate::{
    layers::Confirm,
    stickers::{AddButton, AlbumDesk, AlbumItems, LineForm},
    texts::use_texts,
};

/// The private pack that is open, and what is done with it.
#[component]
pub(super) fn Album(desk: AlbumDesk, album: ReadSignal<AlbumView>) -> Element {
    let texts = use_texts();
    let mut is_renaming = use_signal(|| false);
    let mut is_deleting = use_signal(|| false);
    let is_busy = (desk.is_busy)();
    let shown = album.read();
    let rename = move |name: String| {
        let id = album.peek().id.clone();
        desk.change(
            async move |api| api.rename_album(&id, &name).await,
            move |_| is_renaming.set(false),
        );
    };
    let delete = move |()| {
        let id = album.peek().id.clone();
        desk.change(
            async move |api| api.delete_album(&id).await,
            move |()| desk.say("settings:stickers.deletePackSuccess"),
        );
    };
    rsx! {
        div { class: BOX,
            div { class: "flex flex-wrap items-center justify-between gap-3",
                if is_renaming() {
                    LineForm {
                        class: "flex min-w-0 flex-1 flex-wrap items-center gap-2",
                        first_name: shown.name.clone(),
                        label: texts.get("chat:stickers.packName"),
                        does: texts.get("chat:stickers.rename"),
                        is_busy,
                        onsubmit: rename,
                        onclose: move |()| is_renaming.set(false),
                    }
                } else {
                    div { class: "min-w-0",
                        h3 { class: "truncate text-sm font-semibold text-txt-primary", {shown.name.clone()} }
                        p { class: "text-xs text-txt-tertiary", "{shown.item_count}/{shown.item_limit}" }
                    }
                    div { class: "flex flex-wrap items-center gap-2",
                        button {
                            r#type: "button",
                            disabled: is_busy,
                            class: "sticker-secondary-button",
                            onclick: move |_| is_renaming.set(true),
                            {texts.get("chat:stickers.rename")}
                        }
                        button {
                            r#type: "button",
                            disabled: is_busy,
                            class: "sticker-secondary-button text-txt-danger hover:bg-accent-rose/10",
                            onclick: move |_| is_deleting.set(true),
                            {texts.get("settings:stickers.deletePack")}
                        }
                        AddButton { desk, album, name: texts.get("chat:stickers.addMore") }
                    }
                }
            }
            AlbumItems { desk, album }
        }
        if is_deleting() {
            Confirm {
                title: texts.fill("settings:stickers.deletePackTitle", &[("name", &shown.name)]),
                label: texts.get("settings:stickers.deletePack"),
                is_busy,
                onconfirm: delete,
                onclose: move |()| is_deleting.set(false),
                {texts.get("settings:stickers.deletePackDescription")}
            }
        }
    }
}
