use dioxus::prelude::*;
use veyvox_client::{NoInvite, read_invite};
use veyvox_domain::ids::SpaceId;

use super::{
    enter::use_enter,
    entry::{Asked, Entry, MESSAGE_MOST, ask, enter},
};
use crate::{
    account::use_api,
    layers::Dialog,
    parts::Drawn,
    texts::use_texts,
    windows::{
        space_parts::{Actions, Area, BACK, Failed, Field},
        use_windows,
    },
};

/// How long a link can be that somebody pastes.
const LINK_MOST: usize = 500;

/// How far somebody is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Code,
    /// The managers of this space have to be asked.
    Ask(SpaceId),
    Asked(Asked),
}

/// Why something that was typed or opened leads into no space.
pub(crate) const fn wrong(reason: NoInvite) -> &'static str {
    match reason {
        NoInvite::Empty => "spaces:join.validation.required",
        NoInvite::Link => "spaces:join.validation.invalidLink",
        NoInvite::Path => "spaces:join.validation.linkFormat",
        NoInvite::Halves => "spaces:join.validation.qualifiedFormat",
        NoInvite::Domain => "spaces:join.validation.invalidDomain",
    }
}

/// Into a space, with an invite.
#[component]
pub(in super::super) fn JoinSpace() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let open = use_enter();
    let mut typed = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut message = use_signal(String::new);
    let mut step = use_signal(|| Step::Code);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let close = move |()| windows.close();

    // Whether the code was enough, or what is to be done.
    let mut went = move |entry: Entry| match entry {
        Entry::Entered(id) => {
            windows.close();
            open.call(id);
        }
        Entry::MustAsk(id) => step.set(Step::Ask(id)),
        Entry::Waiting => step.set(Step::Asked(Asked::Waiting)),
    };
    let submit = use_callback(move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let read = match read_invite(&typed.peek(), api.origin()) {
            Ok(read) => read,
            Err(reason) => {
                problem.set(Some(texts.get(wrong(reason))));
                return;
            }
        };
        code.set(read.clone());
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match enter(&api, &read).await {
                Ok(entry) => went(entry),
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    });
    let send = use_callback(move |()| {
        let Step::Ask(id) = step() else {
            return;
        };
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let words = message.peek().clone();
        let code = code.peek().clone();
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            let answer = match ask(&api, id, &words).await {
                Ok(Some(asked)) => {
                    step.set(Step::Asked(asked));
                    Ok(())
                }
                // It is open meanwhile.
                Ok(None) => enter(&api, &code).await.map(&mut went),
                Err(failure) => Err(failure),
            };
            if let Err(failure) = answer {
                problem.set(Some(texts.failure(&failure)));
            }
            is_busy.set(false);
        });
    });
    rsx! {
        Dialog { title: texts.get("spaces:join.title"), onclose: close,
            if let Some(problem) = problem() {
                div { class: "mb-3", Failed { text: problem } }
            }
            match step() {
                Step::Code => rsx! {
                    div { class: "mb-4",
                        Field {
                            text: typed(),
                            name: texts.get("spaces:join.title"),
                            placeholder: texts.get("spaces:join.invitePlaceholder"),
                            most: LINK_MOST,
                            is_first: true,
                            onchange: move |text| typed.set(text),
                            onenter: submit,
                        }
                    }
                    Actions {
                        submit: if is_busy() { texts.get("spaces:join.submitting") } else { texts.get("spaces:join.submit") },
                        is_off: is_busy() || typed.read().trim().is_empty(),
                        onsubmit: submit,
                        oncancel: close,
                    }
                },
                Step::Ask(_) => rsx! {
                    p { class: "text-txt-secondary text-sm mb-3", {texts.get("spaces:join.request.notice")} }
                    Area {
                        text: message(),
                        name: texts.get("spaces:join.request.messageLabel"),
                        placeholder: texts.get("spaces:join.request.messagePlaceholder"),
                        class: "input-standard w-full mb-4 resize-none",
                        most: MESSAGE_MOST,
                        is_first: true,
                        is_off: is_busy(),
                        onchange: move |text| message.set(text),
                        onenter: send,
                    }
                    Actions {
                        submit: if is_busy() { texts.get("spaces:join.request.sending") } else { texts.get("spaces:join.request.send") },
                        is_off: is_busy(),
                        onsubmit: send,
                        oncancel: close,
                        button {
                            r#type: "button",
                            class: "px-3 py-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors flex items-center gap-1 touch:min-h-10",
                            onclick: move |_| {
                                step.set(Step::Code);
                                message.set(String::new());
                                problem.set(None);
                            },
                            Drawn { shape: BACK, size: 14 }
                            {texts.get("common:actions.back")}
                        }
                        div { class: "w-px h-5 bg-tint/10" }
                    }
                },
                Step::Asked(asked) => rsx! {
                    p { role: "status", class: "text-txt-secondary text-sm mb-4",
                        match asked {
                            Asked::Sent => texts.get("spaces:join.request.sent"),
                            Asked::Waiting => texts.get("spaces:join.request.pending"),
                        }
                    }
                    div { class: "flex justify-end",
                        button {
                            r#type: "button",
                            class: "px-4 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors touch:min-h-10",
                            onclick: move |_| windows.close(),
                            {texts.get("common:actions.done")}
                        }
                    }
                },
            }
        }
    }
}
