use dioxus::prelude::*;
use veyvox_domain::stickers::STICKER_NAME_MAX;

use super::{Tray, Way, batch::Waiting, drop::Zone};
use crate::{stickers::NameField, texts::use_texts};

/// One picture, as large as it fits, and its name.
#[component]
pub(super) fn One(tray: Tray, waiting: Waiting, onenter: Callback<()>) -> Element {
    let texts = use_texts();
    let is_busy = (tray.is_busy)();
    let Waiting {
        id,
        file,
        name,
        preview,
        ..
    } = waiting;
    rsx! {
        Zone {
            tray,
            way: Way::Replace,
            name: texts.get("chat:stickers.replace"),
            class: "sticker-dropzone sticker-checkerboard",
            active: "sticker-dropzone-active",
            if let Some(preview) = preview {
                img {
                    src: preview,
                    alt: texts.get("chat:stickers.preview"),
                    class: "h-36 w-full object-contain",
                }
            } else {
                span { class: "block h-36 w-full" }
            }
        }
        div { class: "flex items-center justify-between gap-3 text-xs text-txt-tertiary",
            span { class: "truncate", title: "{file.name}", {file.name.clone()} }
            div { class: "flex shrink-0 items-center gap-2",
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "text-txt-link hover:underline",
                    onclick: move |_| tray.choose(Way::Append),
                    "+ "
                    {texts.get("chat:stickers.addMore")}
                }
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "text-txt-link hover:underline",
                    onclick: move |_| tray.choose(Way::Replace),
                    {texts.get("chat:stickers.replace")}
                }
            }
        }
        div {
            label { class: "mb-1.5 block text-xs font-medium text-txt-secondary",
                {texts.get("chat:stickers.name")}
            }
            NameField {
                value: name,
                most: STICKER_NAME_MAX,
                label: texts.get("chat:stickers.name"),
                class: "input-search w-full",
                is_off: is_busy,
                onchange: move |name| tray.rename(id, name),
                onenter,
            }
        }
    }
}
