use dioxus::prelude::*;
use veyvox_protocol::stickers::StorePack;

use super::{
    card::{Install, Nothing},
    desk::StoreDesk,
};
use crate::{
    stickers::{Loupe, small_of},
    texts::use_texts,
};

/// The packs everybody can have.
#[component]
pub(super) fn Explore(desk: StoreDesk) -> Element {
    const EXPECTED: usize = 6;

    let texts = use_texts();
    rsx! {
        div { class: "relative mb-5",
            Loupe { size: 16, class: "pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 h-4 w-4 text-txt-tertiary" }
            input {
                r#type: "text",
                value: "{desk.words}",
                placeholder: texts.get("chat:stickers.search"),
                "aria-label": texts.get("chat:stickers.search"),
                class: "input-search block w-full pl-9 pr-4 py-2 text-xs",
                oninput: move |event| desk.search(event.value()),
            }
        }
        match &*desk.packs.read() {
            None => rsx! {
                div { class: "grid grid-cols-2 gap-4",
                    for card in 0..EXPECTED {
                        div {
                            key: "{card}",
                            class: "h-44 rounded-2xl bg-surface-base animate-pulse border border-border-soft",
                        }
                    }
                }
            },
            Some(packs) if packs.is_empty() => rsx! {
                Nothing { text: texts.get("chat:stickers.noPacks") }
            },
            Some(packs) => rsx! {
                div { class: "grid grid-cols-2 gap-4",
                    for pack in packs.iter().cloned() {
                        Card { key: "{pack.id}", desk, pack }
                    }
                }
            },
        }
    }
}

#[component]
fn Card(desk: StoreDesk, pack: StorePack) -> Element {
    let texts = use_texts();
    let id = pack.id.clone();
    let count = u64::try_from(pack.item_count).unwrap_or_default();
    rsx! {
        div {
            class: "group cursor-pointer rounded-2xl border border-border-soft bg-surface-base/60 hover:bg-surface-base/90 p-3.5 transition-all flex flex-col justify-between hover:shadow-lg hover:border-border-hard",
            onclick: move |_| desk.preview(id.clone()),
            div {
                div { class: "aspect-video w-full rounded-xl bg-surface-elevated/70 flex items-center justify-center mb-3 overflow-hidden border border-border-soft",
                    if let Some(cover) = &pack.cover_url {
                        img {
                            src: small_of(cover),
                            alt: "{pack.name}",
                            class: "h-full w-full object-contain p-2",
                        }
                    } else {
                        span { class: "text-2xl text-txt-tertiary", "🎨" }
                    }
                }
                h4 { class: "mb-1 text-sm font-semibold text-txt-primary truncate", {pack.name.clone()} }
                if let Some(description) = pack.description.clone().filter(|text| !text.is_empty()) {
                    p { class: "text-xs text-txt-tertiary max-h-8 overflow-hidden mb-2", {description} }
                }
            }
            div { class: "flex items-center justify-between pt-2 border-t border-border-soft/60 mt-2",
                span { class: "text-[11px] text-txt-tertiary",
                    {texts.count("chat:stickers.stickersCount", count)}
                }
                Install { desk, pack, class: "text-xs py-1 px-2.5 touch:min-h-10" }
            }
        }
    }
}
