use dioxus::prelude::*;

use crate::{
    account::use_api,
    terms::{Documents, server_name},
    texts::use_texts,
};

/// What somebody agreed to, to read it again.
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
    let name = api.read().as_ref().map_or_else(String::new, server_name);
    let server = server.read().clone().flatten().unwrap_or_default();
    rsx! {
        div { class: "space-y-4",
            h2 { class: "text-lg font-semibold text-txt-primary", {texts.get("legal:title")} }
            div { Documents { server, server_name: name } }
        }
    }
}
