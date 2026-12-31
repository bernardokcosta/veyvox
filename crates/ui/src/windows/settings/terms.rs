use dioxus::prelude::*;

use veyvox_protocol::InstanceInfo;

use super::page::Page;
use crate::{
    account::use_api,
    host::use_host,
    terms::{Documents, server_name},
    texts::use_texts,
};

/// What somebody agreed to, to read it again, and which program they agreed about.
#[component]
pub(super) fn TermsPage() -> Element {
    let texts = use_texts();
    let api = use_api();
    let server = use_resource(move || async move {
        let api = api.peek().clone()?;
        api.server_terms()
            .await
            .inspect_err(|error| tracing::info!(%error, "the server has no terms to show"))
            .ok()
    });
    let program = use_resource(move || async move {
        let api = api.peek().clone()?;
        api.instance_info()
            .await
            .inspect_err(|error| tracing::info!(%error, "the server does not say what it runs"))
            .ok()
    });
    let name = api.read().as_ref().map_or_else(String::new, server_name);
    let server = server.read().clone().flatten().unwrap_or_default();
    rsx! {
        Page { title: texts.get("legal:title"),
            if let Some(info) = program.read().clone().flatten() {
                Program { info }
            }
            div { Documents { server, server_name: name } }
        }
    }
}

/// What the server runs, and where its source is, which its licence asks to show to everybody.
#[component]
fn Program(info: InstanceInfo) -> Element {
    let texts = use_texts();
    let host = use_host();
    let build = match &info.commit {
        Some(commit) => format!("{} ({commit})", info.version),
        None => info.version,
    };
    let address = info.source_code_url;
    rsx! {
        div { class: "card p-4 flex flex-wrap items-center justify-between gap-3",
            div { class: "flex-1 min-w-[180px]",
                div { class: "text-sm text-txt-primary",
                    {texts.get("common:appName")}
                    " {build}"
                }
                div { class: "text-xs text-txt-tertiary mt-0.5", {texts.get("common:sourceCode.title")} }
            }
            button {
                r#type: "button",
                class: "btn btn-small btn-quiet",
                onclick: move |_| host.open_link(&address),
                {texts.get("common:sourceCode.label")}
            }
        }
    }
}
