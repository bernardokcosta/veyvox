//! The store: packs for everybody, those one made for it, and for admins those that wait
//! to get into it.

mod card;
mod created;
mod desk;
mod editor;
mod explore;
mod frame;
mod preview;
mod reject;
mod reviews;

use dioxus::prelude::*;

use self::{
    created::Created,
    desk::{Edited, StoreDesk, Tab, use_store_desk},
    editor::Editor,
    explore::Explore,
    frame::Frame,
    preview::Preview,
    reject::Reject,
    reviews::Reviews,
};
use crate::{layers::Confirm, parts::Drawn, stickers::CROSS, texts::use_texts};

/// A stall with a roof.
const STORE: &str = "m2 7 4.41-4.41A2 2 0 0 1 7.83 2h8.34a2 2 0 0 1 1.42.59L22 7M4 12v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8M15 22v-4a2 2 0 0 0-2-2h-2a2 2 0 0 0-2 2v4M2 7h20";

/// The window of the store, above everything else.
#[component]
pub(crate) fn StoreWindow(
    /// Other packs may be at hand now.
    onchange: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    rsx! {
        Frame {
            name: texts.get("chat:stickers.store"),
            class: "max-w-3xl h-[620px] max-h-[calc(100vh-2rem-var(--titlebar-inset))] overflow-hidden",
            onclose,
            Store { onchange, onclose }
        }
    }
}

/// What is in the window. It is drawn elsewhere than the window is opened, and keeps its
/// own things there.
#[component]
fn Store(onchange: Callback<()>, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let desk = use_store_desk(onchange);
    let tab = (desk.tab)();
    rsx! {
        div { class: "flex items-center justify-between px-6 pt-4 pb-3 border-b border-border-soft",
            div { class: "flex items-center gap-4",
                h3 { class: "text-lg font-bold text-txt-primary flex items-center gap-2",
                    Drawn { shape: STORE, size: 20, class: "text-accent-primary" }
                    {texts.get("chat:stickers.store")}
                }
                Tabs { desk }
            }
            frame::Leave { onclick: onclose }
        }
        div { class: "flex-1 overflow-y-auto p-6 scrollbar-thin",
            Notes { desk }
            match tab {
                Tab::Explore => rsx! {
                    Explore { desk }
                },
                Tab::Created => rsx! {
                    Created { desk }
                },
                Tab::Reviews => rsx! {
                    Reviews { desk }
                },
            }
        }
        if let Some(pack) = desk.previewed.read().clone() {
            Preview { desk, pack }
        }
        if let Some(pack) = desk.rejecting.read().clone() {
            Reject { desk, pack }
        }
        if let Some(edited) = desk.edited.read().clone() {
            Editor {
                pack: match edited {
                    Edited::New => None,
                    Edited::Pack(id) => Some(id),
                },
                onsubmit: move |()| onchange.call(()),
                onclose: move |()| desk.leave_editor(),
            }
        }
        if let Some(pack) = desk.deleting.read().clone() {
            Confirm {
                title: texts.get("chat:stickers.deletePack"),
                label: texts.get("chat:stickers.deletePack"),
                is_busy: desk.is_busy_with(&pack.id),
                onconfirm: {
                    let id = pack.id.clone();
                    move |()| desk.delete(id.clone())
                },
                onclose: move |()| {
                    let mut deleting = desk.deleting;
                    deleting.set(None);
                },
                {pack.name}
            }
        }
    }
}

#[component]
fn Tabs(desk: StoreDesk) -> Element {
    let texts = use_texts();
    let mut open = desk.tab;
    let waiting = desk.reviews.read().as_ref().map_or(0, Vec::len);
    let tabs = [
        (Tab::Explore, "chat:stickers.explore"),
        (Tab::Created, "chat:stickers.myPacks"),
        (Tab::Reviews, "chat:stickers.reviews"),
    ];
    rsx! {
        div { class: "flex rounded-lg bg-surface-base/80 p-0.5 border border-border-soft",
            for (tab , name) in tabs {
                if tab != Tab::Reviews || desk.is_admin() {
                    button {
                        key: "{name}",
                        r#type: "button",
                        "aria-pressed": "{open() == tab}",
                        class: "flex items-center gap-1.5 px-3 py-1 text-xs font-medium rounded-md transition-colors touch:min-h-10",
                        class: if open() == tab {
                            "bg-surface-elevated text-txt-primary shadow-sm"
                        } else {
                            "text-txt-tertiary hover:text-txt-primary"
                        },
                        onclick: move |_| {
                            if *open.peek() != tab {
                                open.set(tab);
                                desk.load();
                            }
                        },
                        span { {texts.get(name)} }
                        if tab == Tab::Reviews && waiting > 0 {
                            span { class: "px-1.5 rounded-full text-[10px] bg-accent-amber/20 text-accent-amber font-bold",
                                "{waiting}"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What went wrong, and what went well.
#[component]
fn Notes(desk: StoreDesk) -> Element {
    let texts = use_texts();
    let mut done = desk.done;
    rsx! {
        if !desk.problem.read().is_empty() {
            div {
                role: "alert",
                class: "mb-4 p-3 rounded-xl bg-accent-rose/10 border border-accent-rose/20 text-xs text-txt-danger",
                "{desk.problem}"
            }
        }
        if let Some(what) = done() {
            div {
                role: "status",
                class: "mb-4 p-3 rounded-xl bg-accent-mint/10 border border-accent-mint/20 text-xs text-accent-mint flex items-center justify-between",
                span { {texts.get(what)} }
                button {
                    r#type: "button",
                    "aria-label": texts.get("common:actions.close"),
                    class: "text-accent-mint/70 hover:text-accent-mint font-bold",
                    onclick: move |_| done.set(None),
                    Drawn { shape: CROSS, size: 12, line: 3.0 }
                }
            }
        }
    }
}
