use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::Visibility;

use super::requests::Requests;
use crate::{
    texts::use_texts,
    windows::{
        space_forms::visibility::{DESCRIPTION_MOST, Visibilities},
        space_parts::{Area, SmallTitle, length},
    },
};

/// Who can enter a space, and what those read who are invited.
#[component]
pub(super) fn Access(
    space: SpaceId,
    visibility: Visibility,
    /// Whether managers are asked as long as nothing else is saved.
    is_asking: bool,
    description: String,
    onvisibility: Callback<Visibility>,
    ondescription: Callback<String>,
) -> Element {
    let texts = use_texts();
    let counter = [
        ("length", &length(&description) as &dyn std::fmt::Display),
        ("max", &DESCRIPTION_MOST),
    ];
    rsx! {
        div {
            div { class: "flex items-baseline justify-between gap-2",
                SmallTitle { text: texts.get("spaces:settings.access.description.label") }
                span { class: "text-[11px] text-txt-tertiary",
                    {texts.fill("spaces:settings.access.description.counter", &counter)}
                }
            }
            Area {
                text: description,
                name: texts.get("spaces:settings.access.description.label"),
                placeholder: texts.get("spaces:settings.access.description.placeholder"),
                rows: 2,
                most: DESCRIPTION_MOST,
                onchange: ondescription,
            }
            p { class: "text-xs text-txt-tertiary mt-1.5", {texts.get("spaces:settings.access.description.hint")} }
        }
        Visibilities { chosen: visibility, onchoose: onvisibility }
        if is_asking || visibility == Visibility::Request {
            Requests { space }
        }
    }
}
