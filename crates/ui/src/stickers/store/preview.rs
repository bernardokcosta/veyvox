use dioxus::prelude::*;
use veyvox_domain::stickers::PackStatus;
use veyvox_protocol::stickers::StorePack;

use super::{
    card::{Install, Verdict},
    desk::StoreDesk,
    frame::{Frame, Leave},
    reviews::Creator,
};
use crate::{
    stickers::{amount, small},
    texts::use_texts,
};

/// What is in a pack.
#[component]
pub(super) fn Preview(desk: StoreDesk, pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let mut previewed = desk.previewed;
    let close = use_callback(move |()| previewed.set(None));
    let shown = pack.read();
    let items = shown.items.as_deref().unwrap_or_default();
    let is_waiting = shown.status == PackStatus::PendingReview;
    rsx! {
        Frame {
            name: shown.name.clone(),
            class: "max-w-md p-6 max-h-[80vh]",
            onclose: close,
            div { class: "flex items-start justify-between gap-3 mb-4",
                div { class: "min-w-0",
                    h4 { class: "text-base font-bold text-txt-primary break-words", {shown.name.clone()} }
                    div { class: "text-xs text-txt-tertiary mt-1",
                        Creator { name: shown.creator_name.clone() }
                    }
                    if let Some(description) = shown.description.clone().filter(|text| !text.is_empty()) {
                        p { class: "text-xs text-txt-secondary mt-1.5 break-words", {description} }
                    }
                }
                Leave { size: 16, onclick: close }
            }
            div { class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin",
                div { class: "grid grid-cols-4 gap-2 p-1",
                    for item in items {
                        div {
                            key: "{item.id}",
                            title: "{item.name}",
                            class: "aspect-square rounded-xl bg-surface-base/60 p-2 flex items-center justify-center border border-border-soft",
                            img {
                                src: small(&item.token),
                                alt: "{item.name}",
                                class: "w-full h-full object-contain",
                            }
                        }
                    }
                }
            }
            div { class: "flex justify-between items-center pt-4 border-t border-border-soft mt-4",
                span { class: "text-xs text-txt-tertiary",
                    {texts.count("chat:stickers.stickersCount", amount(items.len()))}
                }
                if desk.is_admin() && is_waiting {
                    div { class: "flex items-center gap-2",
                        Verdict { desk, pack }
                    }
                } else {
                    Install { desk, pack }
                }
            }
        }
    }
}
