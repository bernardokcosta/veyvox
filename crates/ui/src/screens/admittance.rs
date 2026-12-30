use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{api::Api, world::World};
use veyvox_protocol::Terms;

use super::field::Card;
use crate::{
    account::{Known, use_api},
    desk::use_desk,
    host::use_host,
    settings::{self, use_settings},
    terms::{Admission, TermsGate, admission, has_other_terms, kept, use_agreement},
    texts::use_texts,
};

/// Shows what is inside once whoever signed in agreed to the terms.
///
/// This is decided when they come in and not again: terms that change meanwhile wait until
/// the app is opened the next time, and interrupt no call.
#[component]
pub(crate) fn Admittance(api: ReadSignal<Api>, children: Element) -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let desk = use_desk();
    let account = use_api();
    let agreement = use_agreement();
    let known: Known = use_context();
    let state = use_hook(|| known.peek().as_ref().and_then(World::terms));
    let first = use_hook(|| {
        let api = api.peek();
        let device = kept(&settings.peek(), api.origin());
        admission(state, agreement.with(api.origin()), device)
    });
    // What is left to agree to.
    let mut asked = use_signal(|| match first {
        Admission::Free | Admission::Owed(_) => None,
        Admission::Asked(needed) => Some(needed),
    });
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);

    use_future(move || async move {
        agreement.forget();
        let api = account.peek().clone();
        if let Admission::Owed(terms) = first
            && let Some(api) = api
            && let Err(error) = api.accept_terms(terms).await
        {
            // They are asked the next time.
            tracing::warn!(%error, "the account does not know that its owner agreed");
        }
    });

    let agree = use_callback(move |terms: Terms| {
        let host = Rc::clone(&host);
        let origin = api.peek().origin().to_string();
        let keep = move || {
            settings::change(&*host, settings, |settings| {
                settings.accepted_terms.insert(origin, terms);
            });
        };
        // A server from before there were any cannot keep it.
        let Some(api) = account.peek().clone().filter(|_| state.is_some()) else {
            keep();
            asked.set(None);
            return;
        };
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            match api.accept_terms(terms).await {
                Ok(()) => {
                    keep();
                    asked.set(None);
                }
                Err(failure) => {
                    if has_other_terms(&failure)
                        && let Ok(info) = api.instance_info().await
                    {
                        asked.set(Some(Terms {
                            server: info.terms_revision,
                            ..terms
                        }));
                    }
                    problem.set(Some(texts.failure(&failure)));
                }
            }
            is_busy.set(false);
        });
    });

    let Some(needed) = asked() else {
        return children;
    };
    rsx! {
        Card {
            // Others have to be read and accepted anew.
            for revision in [needed.server] {
                TermsGate {
                    key: "{revision}",
                    api,
                    server_revision: revision,
                    is_busy: is_busy(),
                    problem: problem(),
                    leave: Some(texts.get("settings:nav.logOut")),
                    onagree: agree,
                    onleave: move |()| desk.sign_out(),
                }
            }
        }
    }
}
