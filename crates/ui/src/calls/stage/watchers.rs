//! Who watches the own share. Only who shares it is told.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_domain::ids::UserId;

use super::super::use_call;
use crate::{
    account::use_view,
    layers::{Align, At, Floating, Handle, Side, use_layers},
    layout::use_layout,
    parts::{Avatar, Face, Icon},
    texts::use_texts,
};

pub(super) const EYE: &str = "M12 4.5C7 4.5 2.73 7.61 1 12c1.73 4.39 6 7.5 11 7.5s9.27-3.11 11-7.5c-1.73-4.39-6-7.5-11-7.5zM12 17c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5zm0-8c-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3-1.34-3-3-3z";

/// How many watch, and who when it is clicked.
#[component]
pub(super) fn Watchers(can_be_clicked: bool) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let mut badge = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    // A finger rests on nobody: it asks for their name with a tap.
    let layout = use_layout();
    let has_names = layout.is_touched() || layout.is_pocket();
    let mut named = use_signal(|| None::<UserId>);
    let watchers = use_call(|session: &Session| session.watchers().cloned().unwrap_or_default());
    let count = watchers.len() as u64;
    let watchers = use_memo(use_reactive!(|watchers| watchers));
    let faces = use_view(move |world| Face::of(world, watchers.read().iter().copied()));
    let faces = faces.unwrap_or_default();
    // Who does not watch any more takes their name along.
    let name = faces.iter().find(|face| Some(face.id) == named());
    let name = name.map(|face| face.name.clone());
    rsx! {
        button {
            r#type: "button",
            class: "flex-shrink-0 flex items-center gap-1 px-1.5 py-0.5 rounded bg-black/60 hover:bg-black/80 text-[11px] font-bold tabular-nums text-white/80 hover:text-white transition-colors touch:min-h-10",
            class: if can_be_clicked { "pointer-events-auto" } else { "pointer-events-none" },
            title: texts.count("voice:stream.watchersLabel", count),
            "aria-haspopup": "dialog",
            "aria-expanded": "{open.read().is_some()}",
            onmounted: move |event| badge.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(badge.peek().as_ref());
            },
            oncontextmenu: move |event| {
                event.prevent_default();
                event.stop_propagation();
            },
            onclick: move |event| {
                event.stop_propagation();
                let next = badge().filter(|_| open.peek().is_none());
                open.set(next);
                named.set(None);
            },
            Icon { shape: EYE, size: 12 }
            "{count}"
        }
        if let Some(at) = open() {
            Floating {
                at: At::Element(at),
                side: Side::Below,
                align: Align::Start,
                gap: 6.0,
                ondismiss: move |()| open.set(None),
                div {
                    role: "dialog",
                    "aria-label": texts.get("voice:stream.watchersTitle"),
                    class: "min-w-[200px] glass rounded-lg overflow-hidden",
                    div { class: "px-3 py-2 border-b border-border-hard text-xs font-bold uppercase tracking-wider text-txt-tertiary",
                        {texts.count("voice:stream.watchersHeading", count)}
                    }
                    if count == 0 {
                        p { class: "px-3 py-3 text-[13px] text-txt-secondary", {texts.get("voice:stream.watchersEmpty")} }
                    } else {
                        // Six in a row, and two rows before it scrolls.
                        div { class: "mx-[9px] my-[7px] p-[3px] flex flex-wrap gap-1.5 w-[236px] max-h-[76px] overflow-y-auto",
                            for face in faces {
                                div {
                                    key: "{face.id}",
                                    class: "flex items-center justify-center rounded-full touch:w-10 touch:h-10",
                                    class: if named() == Some(face.id) { "ring-2 ring-accent-primary" },
                                    title: "{face.name}",
                                    onclick: move |_| {
                                        if has_names {
                                            let next = Some(face.id).filter(|id| *named.peek() != Some(*id));
                                            named.set(next);
                                        }
                                    },
                                    Avatar {
                                        picture: face.picture,
                                        name: face.name.clone(),
                                        id: face.id.to_string(),
                                        color: face.color,
                                        size: 32,
                                    }
                                }
                            }
                        }
                        if let Some(name) = name {
                            p {
                                "aria-live": "polite",
                                class: "px-3 pb-2.5 -mt-1 text-[13px] font-medium text-txt-primary truncate max-w-[246px]",
                                {name}
                            }
                        }
                    }
                }
            }
        }
    }
}
