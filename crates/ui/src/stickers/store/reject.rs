use dioxus::prelude::*;
use veyvox_protocol::stickers::StorePack;

use super::{
    desk::StoreDesk,
    frame::{Frame, Leave},
};
use crate::{layers::focus, texts::use_texts};

/// Asks why a pack is sent back.
#[component]
pub(super) fn Reject(desk: StoreDesk, pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let mut rejecting = desk.rejecting;
    let mut why = use_signal(String::new);
    let close = use_callback(move |()| rejecting.set(None));
    let is_busy = desk.is_busy_with(&pack.read().id);
    rsx! {
        Frame {
            name: texts.get("chat:stickers.rejectTitle"),
            class: "max-w-md p-6",
            is_busy,
            onclose: close,
            div { class: "flex items-center justify-between mb-3",
                h4 { class: "text-base font-bold text-txt-primary flex items-center gap-2",
                    span { class: "text-accent-rose", "⚠️" }
                    {texts.get("chat:stickers.rejectTitle")}
                }
                Leave { size: 16, is_off: is_busy, onclick: close }
            }
            p { class: "text-xs text-txt-secondary mb-3 break-words",
                {texts.get("chat:stickers.packName")}
                ": "
                strong { class: "text-txt-primary", {pack.read().name.clone()} }
            }
            label { class: "block text-xs font-medium text-txt-secondary mb-1.5",
                {texts.get("chat:stickers.rejectReason")}
            }
            textarea {
                rows: "4",
                value: "{why}",
                placeholder: texts.get("chat:stickers.rejectPlaceholder"),
                "aria-label": texts.get("chat:stickers.rejectReason"),
                class: "w-full rounded-lg border border-border-soft bg-surface-base/80 p-2.5 text-xs text-txt-primary placeholder:text-txt-tertiary focus:border-accent-primary focus:outline-none resize-none mb-4",
                oninput: move |event| why.set(event.value()),
                onmounted: move |event| focus(&event),
            }
            div { class: "flex justify-end gap-2",
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "sticker-secondary-button text-xs",
                    onclick: move |_| {
                        if !is_busy {
                            close.call(());
                        }
                    },
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "px-3.5 py-1.5 text-xs font-medium rounded-lg text-white bg-accent-rose hover:bg-accent-rose/90 transition-colors disabled:opacity-50 touch:min-h-10",
                    onclick: move |_| desk.reject(pack.peek().id.clone(), &why.peek()),
                    if is_busy {
                        "…"
                    } else {
                        {texts.get("chat:stickers.rejectConfirm")}
                    }
                }
            }
        }
    }
}
