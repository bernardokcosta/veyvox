use dioxus::prelude::*;
use veyvox_client::{Token, api::Api};
use veyvox_protocol::AuthResponse;

use super::{field::Card, invited::Invited, register::Register, sign_in::SignIn};
use crate::{
    address::{Gate, use_address, use_gate_in_address},
    app::{Stage, use_stage},
    host::use_host,
    parts::SourceLink,
};

/// Signing in and signing up.
#[component]
pub(crate) fn Entrance(api: Api) -> Element {
    let host = use_host();
    let mut stage = use_stage();
    let address = use_address();
    let mut gate = address.gate;
    use_gate_in_address();
    let info = use_resource({
        let api = api.clone();
        move || {
            let api = api.clone();
            async move { api.instance_info().await.ok() }
        }
    });
    let enter = {
        let api = api.clone();
        use_callback(move |answer: AuthResponse| {
            let token = Token::new(answer.token);
            host.keep_token(api.origin(), Some(token.clone()));
            stage.set(Stage::Inside(api.clone(), token));
        })
    };

    if gate() == Gate::Invited
        && let Some(code) = address.invitation()
    {
        return rsx! {
            for code in [code] {
                Invited { key: "{code}", api: api.clone(), code }
            }
        };
    }
    let info = info.read().clone().flatten();
    rsx! {
        Card {
            if gate() == Gate::SignUp {
                Register {
                    api,
                    needs_invite: info.as_ref().is_some_and(|info| !info.registration_open),
                    onenter: enter,
                    onleave: move |()| gate.set(Gate::SignIn),
                }
            } else {
                SignIn {
                    api,
                    onenter: enter,
                    onleave: move |()| gate.set(Gate::SignUp),
                }
            }
            if let Some(info) = info {
                div { class: "mt-6 pt-4 border-t border-tint/[0.04] flex justify-center",
                    SourceLink { info }
                }
            }
        }
    }
}
