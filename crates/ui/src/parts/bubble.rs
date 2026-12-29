//! What appears next to something for as long as the mouse is on it.

use dioxus::{html::geometry::PixelsRect, prelude::*};
use veyvox_protocol::sticker_address;

use crate::texts::use_texts;

const DISTANCE: f64 = 8.0;

/// What is shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Bubble {
    /// Who reacted, in three parts: before the names, the names, after them.
    Reactors {
        emoji: String,
        sentence: [String; 3],
    },
}

/// On which side of the thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Above,
}

/// Shows it above everything else, where nothing cuts it off.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct BubbleLayer(Signal<Option<(Bubble, PixelsRect, Side)>>);

impl BubbleLayer {
    pub(crate) fn new() -> Self {
        Self(Signal::new(None))
    }

    pub(crate) fn show(mut self, bubble: Bubble, around: PixelsRect, side: Side) {
        self.0.set(Some((bubble, around, side)));
    }

    pub(crate) fn hide(mut self) {
        if self.0.peek().is_some() {
            self.0.set(None);
        }
    }
}

/// Where it appears. Once, at the end of everything.
#[component]
pub(crate) fn Bubbles() -> Element {
    let texts = use_texts();
    let layer: BubbleLayer = use_context();
    let shown = layer.0.read();
    let Some((bubble, around, side)) = shown.as_ref() else {
        return rsx! {};
    };
    let (left, top) = match side {
        Side::Above => (around.center().x, around.min_y() - DISTANCE),
    };
    let Bubble::Reactors {
        emoji,
        sentence: [before, names, after],
    } = bubble;
    let sticker = sticker_address(emoji);
    let form = if sticker.is_some() {
        "flex-col w-[224px] rounded-xl overflow-hidden"
    } else {
        "rounded-md px-2.5 py-1.5 gap-2 max-w-[360px]"
    };
    rsx! {
        div {
            role: "tooltip",
            class: "glass flex items-center pointer-events-none animate-fade-in fixed z-[300] {form}",
            style: "left:{left}px;top:{top}px;transform:translate(-50%,-100%)",
            if let Some(sticker) = sticker {
                div { class: "w-full p-4",
                    img {
                        src: "{sticker}",
                        alt: texts.get("chat:stickers.preview"),
                        class: "w-full h-40 object-contain",
                    }
                }
            } else {
                span { class: "text-[16px] leading-none flex-shrink-0", "{emoji}" }
            }
            span {
                class: "text-[13px] leading-[18px] text-txt-secondary [overflow-wrap:anywhere]",
                class: if sticker.is_some() { "w-full border-t border-border-soft px-3 py-2.5 text-center" },
                "{before}"
                span { class: "font-medium text-txt-primary", "{names}" }
                "{after}"
            }
        }
    }
}
