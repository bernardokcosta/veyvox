use dioxus::prelude::*;

use super::{Tray, Way};
use crate::{
    layers::{Held, use_held},
    parts::Drawn,
    stickers::PICTURE,
    texts::use_texts,
};

impl Tray {
    /// Files were let go of here.
    fn drop(self, held: Held, event: &DragEvent, way: Way) {
        let files = held.drop(event);
        self.take(files, way);
    }
}

/// Where pictures are dropped as long as there are none.
#[component]
pub(super) fn DropZone(tray: Tray) -> Element {
    let texts = use_texts();
    rsx! {
        Zone {
            tray,
            way: Way::Replace,
            name: texts.get("chat:stickers.chooseImage"),
            class: "sticker-dropzone",
            active: "sticker-dropzone-active",
            span { class: "flex h-12 w-12 items-center justify-center rounded-2xl bg-accent-primary/10 text-accent-primary",
                Drawn { shape: PICTURE, size: 26, line: 1.5 }
            }
            span { class: "text-sm font-medium", {texts.get("chat:stickers.dropImage")} }
            span { class: "text-xs text-txt-tertiary", {texts.get("chat:stickers.pasteHint")} }
        }
    }
}

/// Takes files that are dropped on it, and lets somebody choose some with a click.
#[component]
pub(super) fn Zone(
    tray: Tray,
    way: Way,
    name: String,
    class: &'static str,
    /// How it looks as well while files are held over it.
    active: &'static str,
    #[props(default)] passive: &'static str,
    children: Element,
) -> Element {
    let held = use_held();
    let look = if held.is_over() && !(tray.is_busy)() {
        active
    } else {
        passive
    };
    rsx! {
        button {
            r#type: "button",
            disabled: (tray.is_busy)(),
            "aria-label": "{name}",
            class: "{class} {look}",
            onclick: move |_| tray.choose(way),
            ondragenter: move |event| held.enter(&event),
            ondragover: move |event| held.over(&event),
            ondragleave: move |_| held.leave(),
            ondrop: move |event| tray.drop(held, &event, way),
            {children}
        }
    }
}
