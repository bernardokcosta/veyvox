use dioxus::prelude::*;
use veyvox_protocol::channels::BITRATES;

use crate::{
    texts::use_texts,
    windows::space_parts::{Choosable, Tiles},
};

/// A wave that has more to it the better the quality is.
const fn shape(bitrate: i64) -> &'static str {
    match bitrate {
        ..=64 => "M9 10.5v3M12 7.5v9M15 10.5v3",
        65..=128 => "M6 10.5v3M9 7.5v9M12 10v4M15 5.5v13M18 10.5v3",
        _ => "M3 10.5v3M6 7v10M9 10v4M12 3.5v17M15 8.5v7M18 5.5v13M21 10.5v3",
    }
}

/// How good voices sound in a voice channel.
#[component]
pub(super) fn VoiceQuality(chosen: i64, is_off: bool, onchoose: Callback<i64>) -> Element {
    let texts = use_texts();
    let text = move |key: &str| texts.get(&format!("spaces:channel.settings.voiceQuality.{key}"));
    let choices = BITRATES.map(|bitrate| Choosable {
        id: bitrate,
        label: texts.fill(
            "spaces:channel.settings.voiceQuality.option",
            &[("value", &bitrate)],
        ),
        shape: shape(bitrate),
        hint: text(&format!("description.{bitrate}")),
    });
    rsx! {
        div {
            Tiles {
                title: text("label"),
                choices: choices.to_vec(),
                chosen,
                is_off,
                onchoose,
            }
            p { class: "text-xs text-txt-tertiary mt-1.5", {text("hint")} }
        }
    }
}
