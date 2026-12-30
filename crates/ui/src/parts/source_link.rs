use dioxus::prelude::*;
use veyvox_protocol::InstanceInfo;

use crate::{host::use_host, texts::use_texts};

/// Where the source of the server is, which its licence asks to show to everybody.
#[component]
pub(crate) fn SourceLink(info: InstanceInfo) -> Element {
    let host = use_host();
    let texts = use_texts();
    let build = match &info.commit {
        Some(commit) => format!("v{} ({commit})", info.version),
        None => format!("v{}", info.version),
    };
    let address = info.source_code_url;
    rsx! {
        button {
            r#type: "button",
            class: "inline-flex items-center gap-1.5 text-left text-xs text-txt-tertiary hover:text-txt-secondary transition-colors",
            title: texts.get("common:sourceCode.title"),
            onclick: move |_| host.open_link(&address),
            svg {
                class: "flex-shrink-0",
                width: "12",
                height: "12",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "2",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                "aria-hidden": "true",
                polyline { points: "16 18 22 12 16 6" }
                polyline { points: "8 6 2 12 8 18" }
            }
            span { {texts.fill("common:sourceCode.labelWithBuild", &[("build", &build)])} }
        }
    }
}
