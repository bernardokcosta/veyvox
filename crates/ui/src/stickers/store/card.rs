//! What the lists of packs have in common.

use dioxus::prelude::*;
use veyvox_domain::stickers::PackStatus;
use veyvox_protocol::stickers::StorePack;

use super::desk::{StoreDesk, stage};
use crate::{stickers::small_of, texts::use_texts};

/// The picture of a pack in a list.
#[component]
pub(super) fn Cover(address: Option<String>, name: String) -> Element {
    rsx! {
        div { class: "h-12 w-12 shrink-0 rounded-lg bg-surface-elevated flex items-center justify-center overflow-hidden border border-border-soft",
            if let Some(address) = address {
                img {
                    src: small_of(&address),
                    alt: "{name}",
                    class: "h-full w-full object-contain p-1",
                }
            } else {
                span { class: "text-lg", "🎨" }
            }
        }
    }
}

/// Where a pack is on its way into the store.
#[component]
pub(super) fn Stage(pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let pack = pack.read();
    let (color, name) = match stage(&pack) {
        _ if pack.status == PackStatus::Active => MINT,
        PackStatus::Approved => MINT,
        PackStatus::PendingReview => (
            "bg-accent-amber/10 text-accent-amber border border-accent-amber/20",
            "chat:stickers.pendingReview",
        ),
        PackStatus::Rejected => (
            "bg-accent-rose/10 text-accent-rose border border-accent-rose/20",
            "chat:stickers.rejected",
        ),
        _ => ("bg-surface-input text-txt-tertiary", "chat:stickers.draft"),
    };
    rsx! {
        span { class: "shrink-0 px-2 py-0.5 text-[10px] font-medium rounded-full {color}",
            {texts.get(name)}
        }
    }
}

const MINT: (&str, &str) = (
    "bg-accent-mint/10 text-accent-mint border border-accent-mint/20",
    "chat:stickers.approved",
);

/// Says that a list has nothing in it.
#[component]
pub(super) fn Nothing(text: String, #[props(default)] children: Element) -> Element {
    rsx! {
        div { class: "flex flex-col items-center justify-center py-16 text-center text-txt-tertiary",
            p { class: "text-sm", {text} }
            {children}
        }
    }
}

/// Stands where the packs of a list will be.
#[component]
pub(super) fn Expected(height: &'static str) -> Element {
    const ROWS: usize = 3;

    rsx! {
        div { class: "space-y-3",
            for row in 0..ROWS {
                div {
                    key: "{row}",
                    class: "{height} rounded-xl bg-surface-base animate-pulse border border-border-soft",
                }
            }
        }
    }
}

/// Has a pack at hand, or no longer.
#[component]
pub(super) fn Install(
    desk: StoreDesk,
    pack: ReadSignal<StorePack>,
    #[props(default)] class: &'static str,
) -> Element {
    let texts = use_texts();
    let is_installed = pack.read().is_installed == Some(true);
    let kind = if is_installed {
        "sticker-secondary-button"
    } else {
        "sticker-primary-button"
    };
    rsx! {
        button {
            r#type: "button",
            class: "{kind} {class}",
            onclick: move |event| {
                event.stop_propagation();
                desk.install(&pack.peek());
            },
            if is_installed {
                "✓ "
                {texts.get("chat:stickers.installed")}
            } else {
                "+ "
                {texts.get("chat:stickers.install")}
            }
        }
    }
}

/// What an admin says about a pack.
#[component]
pub(super) fn Verdict(desk: StoreDesk, pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let is_busy = desk.is_busy_with(&pack.read().id);
    let mut rejecting = desk.rejecting;
    rsx! {
        button {
            r#type: "button",
            disabled: is_busy,
            class: "px-3 py-1.5 text-xs font-medium rounded-lg text-txt-danger bg-accent-rose/10 hover:bg-accent-rose/20 border border-accent-rose/20 transition-colors disabled:opacity-50 touch:min-h-10",
            onclick: move |_| {
                if !is_busy {
                    rejecting.set(Some(pack.peek().clone()));
                }
            },
            {texts.get("chat:stickers.reject")}
        }
        button {
            r#type: "button",
            disabled: is_busy,
            class: "px-3 py-1.5 text-xs font-medium rounded-lg text-accent-mint bg-accent-mint/10 hover:bg-accent-mint/20 border border-accent-mint/20 transition-colors disabled:opacity-50 touch:min-h-10",
            onclick: move |_| desk.approve(pack.peek().id.clone()),
            if is_busy {
                "…"
            } else {
                {texts.get("chat:stickers.approve")}
            }
        }
    }
}
