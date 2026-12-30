use dioxus::prelude::*;
use veyvox_protocol::stickers::StorePack;

use super::{
    card::{Cover, Expected, Nothing, Verdict},
    desk::StoreDesk,
};
use crate::texts::use_texts;

/// The packs that wait for an admin.
#[component]
pub(super) fn Reviews(desk: StoreDesk) -> Element {
    let texts = use_texts();
    rsx! {
        match &*desk.reviews.read() {
            None => rsx! {
                Expected { height: "h-24" }
            },
            Some(packs) if packs.is_empty() => rsx! {
                Nothing { text: texts.get("chat:stickers.noReviews") }
            },
            Some(packs) => rsx! {
                div { class: "space-y-3",
                    for pack in packs.iter().cloned() {
                        Row { key: "{pack.id}", desk, pack }
                    }
                }
            },
        }
    }
}

#[component]
fn Row(desk: StoreDesk, pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let shown = pack.read();
    let count = u64::try_from(shown.item_count).unwrap_or_default();
    let count = texts.count("chat:stickers.stickersCount", count);
    rsx! {
        div { class: "p-4 rounded-xl border border-border-soft bg-surface-base/60 flex flex-col justify-between gap-4",
            div { class: "flex items-start gap-3 min-w-0",
                Cover { address: shown.cover_url.clone(), name: shown.name.clone() }
                div { class: "min-w-0",
                    div { class: "flex items-center gap-2",
                        h4 { class: "text-sm font-semibold text-txt-primary truncate", {shown.name.clone()} }
                        span { class: "shrink-0 px-2 py-0.5 text-[10px] font-medium rounded-full bg-accent-amber/10 text-accent-amber border border-accent-amber/20",
                            {texts.get("chat:stickers.pendingReview")}
                        }
                    }
                    div { class: "flex flex-wrap items-center gap-x-3 gap-y-1 mt-1 text-xs text-txt-tertiary",
                        Creator { name: shown.creator_name.clone() }
                        span { "•" }
                        span { "v{shown.current_version} · {count}" }
                    }
                    if let Some(description) = shown.description.clone().filter(|text| !text.is_empty()) {
                        p { class: "text-xs text-txt-secondary mt-1.5 max-h-8 overflow-hidden",
                            {description}
                        }
                    }
                }
            }
            div { class: "flex items-center gap-2 shrink-0 self-end",
                button {
                    r#type: "button",
                    class: "sticker-secondary-button text-xs",
                    onclick: move |_| desk.preview_draft(pack.peek().id.clone()),
                    {texts.get("chat:stickers.viewStickers")}
                }
                Verdict { desk, pack }
            }
        }
    }
}

/// Who made a pack.
#[component]
pub(super) fn Creator(name: Option<String>) -> Element {
    let texts = use_texts();
    let name = name.filter(|name| !name.is_empty());
    rsx! {
        span {
            {texts.get("chat:stickers.creator")}
            ": "
            strong { class: "text-txt-secondary font-medium",
                {name.unwrap_or_else(|| "—".to_owned())}
            }
        }
    }
}
