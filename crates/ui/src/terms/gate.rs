use dioxus::prelude::*;
use veyvox_client::api::Api;
use veyvox_protocol::{ServerTerms, Terms};

use super::{Documents, needed, server_name};
use crate::{
    parts::{Check, Problem, Spinner},
    texts::use_texts,
};

/// Lets nobody on before they agreed.
#[component]
pub(crate) fn TermsGate(
    api: ReadSignal<Api>,
    /// The revision of the terms of the server, or 0 if it has none.
    server_revision: u32,
    /// Whether it is being kept that they agreed.
    #[props(default)]
    is_busy: bool,
    /// Why that did not work.
    #[props(!optional)]
    problem: Option<String>,
    /// What else there is to do, if there is anything.
    #[props(!optional)]
    leave: Option<String>,
    onagree: Callback<Terms>,
    onleave: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut is_adult = use_signal(|| false);
    let mut accepts_veyvox = use_signal(|| false);
    let mut accepts_server = use_signal(|| false);
    let mut documents = use_resource(use_reactive!(|server_revision| async move {
        if server_revision == 0 {
            return Ok(ServerTerms::default());
        }
        let api = api.peek().clone();
        api.server_terms().await
    }));

    let name = server_name(&api.read());
    let documents_now = documents.read().clone();
    let revision = match &documents_now {
        Some(Ok(server)) => Some(server.revision),
        _ => None,
    };
    let has_own = revision.is_some_and(|revision| revision > 0);
    let is_ready = revision.is_some()
        && is_adult()
        && accepts_veyvox()
        && (accepts_server() || !has_own)
        && !is_busy;
    rsx! {
        div { class: "text-center mb-5",
            h1 { class: "text-2xl font-bold text-txt-primary", {texts.get("legal:gate.title")} }
            p { class: "text-txt-tertiary mt-1 break-words",
                {texts.fill("legal:gate.subtitle", &[("server", &name)])}
            }
        }
        if let Some(problem) = problem {
            Problem { text: problem }
        }
        match documents_now {
            None => rsx! {
                div { role: "status", "aria-label": texts.get("legal:gate.loading"),
                    Spinner { class: "py-10 text-txt-tertiary" }
                }
            },
            Some(Err(failure)) => rsx! {
                Problem { text: texts.failure(&failure) }
                button {
                    r#type: "button",
                    class: "text-sm text-accent-primary hover:underline touch:min-h-10",
                    onclick: move |_| documents.restart(),
                    {texts.get("common:actions.retry")}
                }
            },
            Some(Ok(server)) => rsx! {
                Documents { server, server_name: name.clone(), class: "h-64 overflow-y-auto" }
                div { class: "space-y-3 my-5",
                    Promise {
                        text: texts.get("legal:gate.adult"),
                        is_on: is_adult(),
                        onchange: move |is_on| is_adult.set(is_on),
                    }
                    Promise {
                        text: texts.get("legal:gate.acceptVeyvox"),
                        is_on: accepts_veyvox(),
                        onchange: move |is_on| accepts_veyvox.set(is_on),
                    }
                    if has_own {
                        Promise {
                            text: texts.fill("legal:gate.acceptServer", &[("server", &name)]),
                            is_on: accepts_server(),
                            onchange: move |is_on| accepts_server.set(is_on),
                        }
                    }
                }
            },
        }
        button {
            r#type: "button",
            disabled: !is_ready,
            class: "w-full py-2.5 bg-accent-primary hover:bg-accent-primary/80 text-white font-medium rounded transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
            onclick: move |_| {
                if let Some(revision) = revision.filter(|_| is_ready) {
                    onagree.call(needed(revision));
                }
            },
            {texts.get(if is_busy { "legal:gate.saving" } else { "common:actions.continue" })}
        }
        if let Some(leave) = leave {
            button {
                r#type: "button",
                class: "mt-3 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10",
                onclick: move |_| onleave.call(()),
                {leave}
            }
        }
    }
}

/// A sentence with a box to tick.
#[component]
fn Promise(text: String, is_on: bool, onchange: Callback<bool>) -> Element {
    rsx! {
        div {
            class: "flex items-start gap-2.5 cursor-pointer text-sm text-txt-secondary",
            onclick: move |_| onchange.call(!is_on),
            div { class: "pt-0.5", Check { is_on, name: text.clone(), size: 18, onchange } }
            span { class: "min-w-0 break-words", {text} }
        }
    }
}
