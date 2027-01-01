//! What is around every conversation: the spaces, their channels, and the own account.

mod area;
pub(crate) mod channels;
pub(crate) mod conversations;
pub(crate) mod direct;
mod edges;
mod find;
pub(crate) mod friends;
mod header;
mod joining;
pub(crate) mod main;
mod own_card;
pub(crate) mod rail;
mod resize;
pub(crate) mod right;
mod under;
pub(crate) mod voice;

use std::collections::BTreeMap;

use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, SpaceId};

use self::{
    area::OwnArea, channels::Channels, conversations::Conversations, edges::INSET, main::Main,
    rail::Rail, resize::use_width, right::Right, under::use_under_provider,
};
use crate::{
    account::Known,
    calls::use_look,
    layout::use_layout,
    own::use_own,
    place::{Place, settled, still_there, use_place},
};
pub(crate) use edges::{use_edges_of_frame, use_edges_provider};
pub(crate) use rail::use_can_create;
pub(crate) use right::RightToggle;
pub(crate) use voice::{GuestList, use_guests};

/// Under this name the device keeps the channel that was last open in each space.
const LAST_CHANNELS: &str = "last-channels";

/// Everything somebody sees who is signed in.
#[component]
pub(crate) fn Frame() -> Element {
    let place = use_place();
    let under = use_under_provider();

    let width = use_width()();
    let mut edges = use_edges_of_frame();
    // The call covers everything else then. What is hidden keeps its state.
    let is_full = use_look().is_full;
    rsx! {
        div {
            class: "h-full grid grid-rows-[minmax(0,1fr)] bg-surface-base overflow-hidden",
            style: if is_full() { "grid-template-columns:1fr" } else { "grid-template-columns:{width}px 1fr" },
            div {
                class: if is_full() { "hidden" } else { "flex min-w-0" },
                Rail {}
                match place() {
                    Place::Home(_) => rsx! {
                        Conversations {}
                    },
                    Place::Space(id, _) => rsx! {
                        // A key counts only in a list: another space is another one from scratch.
                        for id in [id] {
                            Channels { key: "{id}", id }
                        }
                    },
                }
                OwnArea { width: width - 16, onheight: move |height| {
                    under.set(height);
                    edges.write().own = (f64::from(width - 16) + INSET, height + INSET);
                } }
            }
            div { class: "flex-1 flex min-w-0 min-h-0 bg-surface-chat relative",
                Main {}
                Right {}
            }
        }
    }
}

/// Leaves places that are gone, and opens a channel in a space that shows none.
pub(crate) fn use_guard() {
    let layout = use_layout();
    let known: Known = use_context();
    let mut place = use_place();
    let own = use_own();
    let mut last = use_signal(|| {
        let last: Option<BTreeMap<SpaceId, ConversationId>> = own.load(LAST_CHANNELS);
        last.unwrap_or_default()
    });
    let better = use_memo(move || {
        let known = known.read();
        let world = known.as_ref()?;
        let here = place();
        let there = if layout.is_pocket() {
            still_there(world, here)
        } else {
            settled(world, here, |space| last.peek().get(&space).copied())
        };
        (there != here).then_some(there)
    });
    use_effect(move || {
        if let Some(better) = better() {
            place.set(better);
        } else if let Place::Space(space, Some(channel)) = place() {
            let before = last.write().insert(space, channel);
            if before != Some(channel) {
                own.save(LAST_CHANNELS, &*last.peek());
            }
        }
    });
}

/// While the server has said nothing yet.
#[component]
pub(crate) fn Skeleton() -> Element {
    let delay = |index: usize| format!("animation-delay:{}ms", index * 100);
    rsx! {
        div { class: "h-full flex bg-surface-base", role: "status",
            div { class: "w-[72px] flex flex-col items-center gap-3 pt-4 bg-surface-base flex-shrink-0",
                for index in 0..5 {
                    div { key: "{index}", class: "skeleton skeleton-circle w-12 h-12", style: delay(index) }
                }
            }
            div { class: "w-60 flex bg-surface-channel flex-shrink-0 flex-col pt-4 px-2",
                div { class: "skeleton skeleton-bar w-[60%] h-4 mb-6 ml-2" }
                for index in 0..8 {
                    div { key: "{index}", class: "flex items-center gap-2 px-2 py-1.5 mb-0.5",
                        div { class: "skeleton w-3.5 h-3.5 rounded-sm flex-shrink-0", style: delay(index) }
                        div {
                            class: "skeleton skeleton-bar flex-1",
                            style: "width:{45 + index * 11 % 35}%;{delay(index)}",
                        }
                    }
                }
            }
            div { class: "flex-1 bg-surface-chat flex flex-col",
                div { class: "h-12 flex items-center px-4 border-b border-tint/[0.04]",
                    div { class: "skeleton skeleton-bar w-32 h-3.5" }
                }
                div { class: "flex-1 flex flex-col justify-end px-4 pb-6",
                    for index in 0..6 {
                        div { key: "{index}", class: "flex gap-3 mb-5",
                            div { class: "skeleton skeleton-circle w-10 h-10 flex-shrink-0", style: delay(index) }
                            div { class: "flex-1 space-y-2 pt-1",
                                div {
                                    class: "skeleton skeleton-bar",
                                    style: "width:{20 + index * 7 % 20}%;{delay(index)}",
                                }
                                div {
                                    class: "skeleton skeleton-bar h-2.5",
                                    style: "width:{50 + index * 13 % 40}%;{delay(index)}",
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
