//! Small parts that every view of the sounds has.

use dioxus::prelude::*;

use super::board::use_board;
use crate::{
    parts::{Icon, Slider},
    texts::use_texts,
};

pub(super) const PLAY: &str = "M8 5v14l11-7L8 5z";
pub(super) const STOP: &str = "M6 6h12v12H6z";
pub(super) const LISTEN: &str = "M12 3a9 9 0 0 0-9 9v7a2 2 0 0 0 2 2h4v-8H5v-1a7 7 0 0 1 14 0v1h-4v8h4a2 2 0 0 0 2-2v-7a9 9 0 0 0-9-9z";
pub(super) const STAR: &str = "m22 9.24-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z";
pub(super) const FULL_STAR: &str = "M12 17.27 18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27z";
pub(super) const PENCIL: &str = "M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z";
pub(super) const BIN: &str =
    "M6 19a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z";
pub(super) const PLUS: &str = "M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z";
pub(super) const MINUS: &str = "M19 13H5v-2h14v2z";
pub(super) const SEARCH: &str = "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0a4.5 4.5 0 1 1 0-9 4.5 4.5 0 0 1 0 9z";
pub(super) const EXPAND: &str = "M14 3v2h3.59l-5.3 5.29 1.42 1.42L19 6.41V10h2V3h-7zM5 14H3v7h7v-2H6.41l5.3-5.29-1.42-1.42L5 17.59V14z";
pub(super) const UPLOAD: &str =
    "M11 16h2V7.83l3.59 3.58L18 10l-6-6-6 6 1.41 1.41L11 7.83V16zM4 18h16v2H4z";
pub(super) const BACK: &str = "M15 18l-6-6 6-6";
pub(super) const CROSS: &str = "M18.4 4L12 10.4L5.6 4L4 5.6L10.4 12L4 18.4L5.6 20L12 13.6L18.4 20L20 18.4L13.6 12L20 5.6L18.4 4Z";

/// On the sound that plays.
#[component]
pub(super) fn PlayingBars() -> Element {
    rsx! {
        span {
            "aria-hidden": "true",
            class: "flex items-end gap-0.5 h-3.5 shrink-0 text-accent-primary",
            for delay in ["0ms", "180ms", "90ms"] {
                span {
                    key: "{delay}",
                    class: "soundboard-bar w-[3px] h-full rounded-full bg-current",
                    style: "animation-delay:{delay}",
                }
            }
        }
    }
}

/// How loud sounds are here, and what ends the one that plays, here only.
#[component]
pub(super) fn Volume() -> Element {
    let texts = use_texts();
    let board = use_board();
    let volume = board.kept().read().volume();
    let is_playing = board.is_playing();
    rsx! {
        div { class: "flex items-center gap-3 min-w-0",
            span { class: "text-xs text-txt-secondary truncate shrink min-w-0",
                {texts.get("voice:soundboard.volume")}
            }
            Slider {
                class: "flex-1 min-w-0",
                value: f64::from(volume),
                name: texts.get("voice:soundboard.volume"),
                onchange: move |volume: f64| {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "it goes from 0 to 100"
                    )]
                    board.keep(|kept| kept.set_volume(volume.round() as u16));
                },
            }
            span { class: "w-10 text-right text-xs tabular-nums text-txt-tertiary",
                {texts.percent(volume.into())}
            }
            button {
                r#type: "button",
                disabled: !is_playing,
                title: texts.get("voice:soundboard.stop"),
                class: "w-8 h-8 shrink-0 flex items-center justify-center rounded-lg text-txt-secondary enabled:hover:bg-interactive-hover enabled:hover:text-txt-primary disabled:opacity-40 transition-colors touch:w-10 touch:h-10",
                onclick: move |_| board.stop(),
                Icon { shape: STOP, size: 18 }
            }
        }
    }
}
