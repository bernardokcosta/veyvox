use dioxus::prelude::*;
use veyvox_domain::stickers::PackItemId;
use veyvox_protocol::stickers::PackItem;

use crate::{
    parts::Drawn,
    stickers::{CROSS, PENCIL, small},
    texts::use_texts,
};

const TOOL: &str = "absolute top-1 rounded-full bg-surface-overlay p-1 opacity-0 transition-opacity focus-visible:opacity-100 group-hover:opacity-100 touch-hit touch:opacity-100";

/// The stickers of a pack, with what somebody who may can do with each.
#[component]
pub(crate) fn Tiles(
    items: Vec<PackItem>,
    can_change: bool,
    onrename: Callback<PackItemId>,
    onremove: Callback<PackItemId>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "mt-4 grid grid-cols-6 gap-3",
            for item in items {
                div {
                    key: "{item.id}",
                    title: "{item.name}",
                    class: "group relative aspect-square rounded-xl bg-surface-base p-2",
                    img {
                        src: small(&item.token),
                        alt: "{item.name}",
                        class: "h-full w-full object-contain",
                    }
                    if can_change {
                        button {
                            r#type: "button",
                            "aria-label": texts.fill("chat:stickers.renameNamed", &[("name", &item.name)]),
                            class: "{TOOL} left-1 text-txt-secondary",
                            onclick: {
                                let id = item.id.clone();
                                move |_| onrename.call(id.clone())
                            },
                            Drawn { shape: PENCIL, size: 10 }
                        }
                        button {
                            r#type: "button",
                            "aria-label": texts.get("chat:stickers.remove"),
                            class: "{TOOL} right-1 text-accent-rose",
                            onclick: {
                                let id = item.id.clone();
                                move |_| onremove.call(id.clone())
                            },
                            Drawn { shape: CROSS, size: 10, line: 2.5 }
                        }
                    }
                }
            }
        }
    }
}
