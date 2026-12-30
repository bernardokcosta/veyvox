use dioxus::prelude::*;
use veyvox_client::api::{Api, Failure};
use veyvox_protocol::{AuthResponse, LoginRequest};

use super::field::{Field, Heading, MainButton, Sentence, use_countdown};
use crate::{
    app::{Stage, use_stage},
    host::use_host,
    parts::{Problem, Waiting},
    texts::use_texts,
};

/// Asks for a name and a password.
#[component]
pub(super) fn SignIn(
    api: Api,
    onenter: EventHandler<AuthResponse>,
    /// Somebody wants to sign up instead.
    onleave: EventHandler<()>,
) -> Element {
    let texts = use_texts();
    let mut stage = use_stage();
    let name = use_signal(String::new);
    let password = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let mut seconds = use_countdown();
    let has_choice = use_host().only_server().is_none();

    let submit = {
        let api = api.clone();
        use_callback(move |()| {
            if is_busy() || seconds() > 0 {
                return;
            }
            let request = LoginRequest {
                username: name().trim().to_owned(),
                password: password(),
            };
            problem.set(None);
            if request.username.is_empty() {
                problem.set(Some(texts.get("auth:validation.usernameRequired")));
                return;
            }
            if request.password.is_empty() {
                problem.set(Some(texts.get("auth:validation.passwordRequired")));
                return;
            }
            let api = api.clone();
            spawn(async move {
                is_busy.set(true);
                let answer = api.login(&request).await;
                is_busy.set(false);
                match answer {
                    Ok(answer) => onenter.call(answer),
                    Err(failure) => match seconds_to_wait(&failure) {
                        Some(wait) => seconds.set(wait),
                        None => problem.set(Some(texts.failure(&failure))),
                    },
                }
            });
        })
    };

    let host = api.origin().at("/").authority().to_owned();
    let wait = texts.fill("auth:login.rateLimited.retryIn", &[("seconds", &seconds())]);
    rsx! {
        Heading {
            title: texts.get("auth:login.title"),
            subtitle: texts.get("auth:login.subtitle"),
        }
        if seconds() > 0 {
            Waiting { title: texts.get("auth:login.rateLimited.title"), text: wait.clone() }
        }
        if let Some(problem) = problem() {
            Problem { text: problem }
        }
        Field {
            label: texts.get("common:labels.username"),
            text: name,
            is_first: true,
            onenter: submit,
        }
        Field {
            label: texts.get("common:labels.password"),
            text: password,
            is_secret: true,
            onenter: submit,
        }
        MainButton {
            text: if seconds() > 0 {
                wait
            } else if is_busy() {
                texts.get("auth:login.submitting")
            } else {
                texts.get("common:actions.logIn")
            },
            is_off: is_busy() || seconds() > 0,
            onclick: submit,
        }
        Sentence {
            pieces: texts.pieces("auth:login.registerPrompt", &[]),
            onclick: onleave,
        }
        if has_choice {
            Sentence {
                pieces: texts.pieces("auth:login.currentInstance", &[("host", &host)]),
                title: texts.get("auth:login.changeInstance"),
                onclick: move |()| stage.set(Stage::ChooseServer { instead_of: Some(api.clone()) }),
            }
        }
    }
}

/// How long the server wants to be left alone, if that is why it refused.
pub(super) fn seconds_to_wait(failure: &Failure) -> Option<u64> {
    match failure {
        Failure::Refused(refusal) if refusal.status == 429 => refusal.retry_after,
        _ => None,
    }
}
