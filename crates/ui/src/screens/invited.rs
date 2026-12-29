use dioxus::prelude::*;
use veyvox_client::api::Api;
use veyvox_protocol::Visibility;

use super::field::Card;
use crate::{
    address::{Gate, use_address},
    texts::use_texts,
    windows::{Invalid, Loading, Preview},
};

const MAIN: &str = "bg-accent-primary hover:bg-accent-primary/80 text-white font-medium rounded transition-colors touch:min-h-10";

/// Where an invite leads, for somebody who has to sign in first.
#[component]
pub(super) fn Invited(api: Api, code: String) -> Element {
    let texts = use_texts();
    let mut gate = use_address().gate;
    let preview = use_resource(move || {
        let (api, code) = (api.clone(), code.clone());
        async move { api.invite_preview(&code).await }
    });
    let shown = match &*preview.read() {
        None => rsx! {
            Loading {}
        },
        Some(Err(failure)) => rsx! {
            Invalid { reason: texts.failure(failure),
                button {
                    r#type: "button",
                    class: "px-6 py-2.5 {MAIN}",
                    onclick: move |_| gate.set(Gate::SignIn),
                    {texts.get("common:actions.logIn")}
                }
            }
        },
        Some(Ok(space)) => {
            let must_ask = space.visibility == Visibility::Request;
            let label = if must_ask {
                "auth:join.request.loginToAsk"
            } else {
                "auth:join.loginToJoin"
            };
            rsx! {
                Preview { space: space.clone(), must_ask }
                if must_ask {
                    p { class: "mb-3 text-center text-txt-secondary text-sm",
                        {texts.get("auth:join.request.notice")}
                    }
                }
                div { class: "space-y-3",
                    button {
                        r#type: "button",
                        class: "block w-full py-2.5 {MAIN}",
                        onclick: move |_| gate.set(Gate::SignIn),
                        {texts.get(label)}
                    }
                    button {
                        r#type: "button",
                        class: "block w-full py-2.5 bg-surface-input hover:bg-surface-elevated text-txt-primary font-medium rounded transition-colors",
                        onclick: move |_| gate.set(Gate::SignUp),
                        {texts.get("auth:join.createAccount")}
                    }
                }
            }
        }
    };
    rsx! {
        Card { {shown} }
    }
}
