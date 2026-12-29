//! A picture as large as it fits.

use std::{fmt, rc::Rc};

use dioxus::prelude::*;

use super::use_windows;
use crate::{
    layers::{Above, At, Handle, Item, Kind, use_menu},
    parts::{Icon, shapes::CLOSE},
    texts::use_texts,
    transfers::use_transfers,
};

const SAVE: &str = "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z";
const COPY: &str = "M21 9v10c0 1.1-.9 2-2 2H8c-1.1 0-2-.9-2-2V5c0-1.1.9-2 2-2h7l6 6zm-2 1h-5V4H8v15h11V10zM3 15V3c0-1.1.9-2 2-2h9v2H5v12H3z";
/// Three dots.
const MORE: &str =
    "M5 10a2 2 0 100 4 2 2 0 000-4zm7 0a2 2 0 100 4 2 2 0 000-4zm7 0a2 2 0 100 4 2 2 0 000-4z";

/// What is shown, and what can be done with it. All of that belongs to whoever opened it, so
/// they close it when they go.
#[derive(Clone)]
pub(crate) struct Subject {
    pub(crate) address: String,
    /// What it is called when it is saved.
    pub(crate) name: String,
    /// In bytes, if it is known.
    pub(crate) size: u64,
    pub(crate) owner: ScopeId,
    pub(crate) copy: Rc<dyn Fn()>,
    pub(crate) menu: Rc<dyn Fn() -> Vec<Item>>,
}

impl PartialEq for Subject {
    fn eq(&self, other: &Self) -> bool {
        self.address == other.address && self.owner == other.owner
    }
}

impl fmt::Debug for Subject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Subject")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

#[component]
pub(super) fn Picture(subject: Subject) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let transfers = use_transfers();
    let menu = use_menu();
    let mut more = use_signal(|| None::<Handle>);
    let button = |key: &str, shape: &'static str, act: EventHandler<MouseEvent>| {
        let name = texts.get(key);
        rsx! {
            button {
                r#type: "button",
                class: "text-white/70 hover:text-white transition-colors",
                title: name.clone(),
                "aria-label": name,
                onclick: move |event| {
                    event.stop_propagation();
                    act.call(event);
                },
                Icon { shape }
            }
        }
    };
    let Subject {
        address,
        name,
        size,
        copy,
        menu: items,
        ..
    } = subject;
    let (saved, more_items) = (address.clone(), items.clone());
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: move |()| windows.close(),
            div {
                class: "theme-dark fixed inset-0 z-[200] flex items-center justify-center bg-surface-overlay animate-fade-in cursor-pointer",
                onclick: move |_| windows.close(),
                div { class: "absolute top-4 right-4 flex items-center gap-2 z-10",
                    {button("chat:preview.save", SAVE, EventHandler::new(move |_| {
                        transfers.save(saved.clone(), name.clone(), size);
                    }))}
                    {button("chat:preview.copy", COPY, EventHandler::new(move |_| copy()))}
                    div {
                        class: "flex",
                        onmounted: move |event| more.set(Some(Handle(event.data()))),
                        {button("chat:preview.more", MORE, EventHandler::new(move |_| {
                            if let Some(more) = more() {
                                menu.show(At::Element(more), more_items());
                            }
                        }))}
                    }
                    {button("common:actions.close", CLOSE, EventHandler::new(move |_| windows.close()))}
                }
                img {
                    src: address,
                    alt: texts.get("chat:preview.alt"),
                    class: "max-w-[90vw] max-h-[90vh] object-contain rounded shadow-elevation-high",
                    onclick: move |event| event.stop_propagation(),
                    oncontextmenu: move |event| menu.open(&event, items()),
                }
            }
        }
    }
}
