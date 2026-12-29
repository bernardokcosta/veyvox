use dioxus::prelude::*;
use veyvox_protocol::channels::BITRATES;

use crate::{
    texts::use_texts,
    windows::space_parts::{ChoiceRow, Label, Reply},
};

/// How good voices sound in a voice channel. It is saved as soon as it is chosen.
#[component]
pub(super) fn VoiceQuality(value: i64, can_edit: bool, onsave: Callback<(i64, Reply)>) -> Element {
    let texts = use_texts();
    // Shown already while it is being saved.
    let mut pending = use_signal(|| None::<i64>);
    let shown = pending().unwrap_or(value);
    rsx! {
        div {
            Label { text: texts.get("spaces:channel.settings.voiceQuality.label") }
            div {
                role: "radiogroup",
                "aria-label": texts.get("spaces:channel.settings.voiceQuality.label"),
                class: "min-w-0 space-y-1.5 rounded-lg bg-wash/[0.02] p-1.5",
                for bitrate in BITRATES {
                    ChoiceRow {
                        key: "{bitrate}",
                        label: texts.fill("spaces:channel.settings.voiceQuality.option", &[("value", &bitrate)]),
                        hint: texts.get(&format!("spaces:channel.settings.voiceQuality.description.{bitrate}")),
                        is_on: shown == bitrate,
                        is_dense: true,
                        is_off: !can_edit || pending().is_some(),
                        onchoose: move |()| {
                            if bitrate == value {
                                return;
                            }
                            pending.set(Some(bitrate));
                            let done = Callback::new(move |_| pending.set(None));
                            onsave.call((bitrate, done));
                        },
                    }
                }
            }
            p { class: "text-xs text-txt-tertiary mt-2", {texts.get("spaces:channel.settings.voiceQuality.hint")} }
        }
    }
}
