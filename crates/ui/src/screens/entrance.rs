use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{Token, api::Api};
use veyvox_protocol::AuthResponse;

use super::{field::Card, invited::Invited, register::Register, sign_in::SignIn};
use crate::{
    address::{Gate, use_address, use_gate_in_address},
    app::{Stage, use_stage},
    host::use_host,
    parts::{SourceLink, Spinner},
    settings::{self, use_settings},
    terms::{TermsGate, kept, needed, use_agreement},
    texts::use_texts,
};

/// Signing in and signing up.
#[component]
pub(crate) fn Entrance(api: Api) -> Element {
    let host = use_host();
    let mut stage = use_stage();
    let address = use_address();
    let mut gate = address.gate;
    use_gate_in_address();
    let texts = use_texts();
    let settings = use_settings();
    let agreement = use_agreement();
    let mut info = use_resource({
        let api = api.clone();
        move || {
            let api = api.clone();
            async move { api.instance_info().await.ok() }
        }
    });
    let enter = {
        let api = api.clone();
        let host = Rc::clone(&host);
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
    let is_new = gate() == Gate::SignUp;
    // Whoever makes an account agrees themselves, whoever did it here before them.
    let agreed = agreement.with(api.origin());
    let agreed_before = if is_new {
        agreed
    } else {
        kept(&settings.read(), api.origin())
    };
    let answer = info.read().clone();
    let needed = needed(
        answer
            .as_ref()
            .and_then(|info| Some(info.as_ref()?.terms_revision))
            .unwrap_or_default(),
    );
    let has_agreed = agreed.cover(needed) || agreed_before.cover(needed);
    if !has_agreed && answer.is_none() {
        return rsx! {
            Card { Spinner { class: "py-16 text-txt-tertiary" } }
        };
    }
    if !has_agreed {
        let leave = if is_new {
            Some("common:actions.back")
        } else if host.only_server().is_none() {
            Some("auth:login.changeInstance")
        } else {
            None
        };
        let origin = api.origin().clone();
        let instead_of = api.clone();
        return rsx! {
            Card {
                TermsGate {
                    api,
                    server_revision: needed.server,
                    problem: None,
                    leave: leave.map(|leave| texts.get(leave)),
                    onagree: move |terms| {
                        settings::change(&*host, settings, |settings| {
                            settings.accepted_terms.insert(origin.to_string(), terms);
                        });
                        agreement.set(&origin, terms);
                        // They were changed since the server was asked.
                        if terms != needed {
                            info.restart();
                        }
                    },
                    onleave: move |()| {
                        if is_new {
                            gate.set(Gate::SignIn);
                        } else {
                            stage.set(Stage::ChooseServer { instead_of: Some(instead_of.clone()) });
                        }
                    },
                }
            }
        };
    }
    let instance = answer.flatten();
    rsx! {
        Card {
            if is_new {
                Register {
                    api,
                    needs_invite: instance.as_ref().is_some_and(|info| !info.registration_open),
                    onenter: enter,
                    onoutdated: move |()| {
                        agreement.forget();
                        info.restart();
                    },
                    onleave: move |()| gate.set(Gate::SignIn),
                }
            } else {
                SignIn {
                    api,
                    onenter: enter,
                    onleave: move |()| gate.set(Gate::SignUp),
                }
            }
            if let Some(info) = instance {
                div { class: "mt-6 pt-4 border-t border-tint/[0.04] flex justify-center",
                    SourceLink { info }
                }
            }
        }
    }
}
