//! What went wrong on the server and in the clients, for whoever wants to do something
//! about it.

use std::fmt::Write as _;

use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::admin::{FailureKind, KnownFailure};

use super::parts::{BOX, CopyButton, Heading, NotYet, QUIET};
use crate::{account::use_api, host::now_ms, texts::use_texts};

const ERROR: &str = "error";

/// Where it was, as short as it can be said.
fn place(kind: &FailureKind) -> String {
    if let Some(frame) = kind.frames.first() {
        return frame.clone();
    }
    let status = kind.status.map(|status| status.to_string());
    let parts = [kind.method.clone(), kind.route.clone(), status];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Whose failure it is: `desktop 1.19.0 windows-x86_64`, or `server`.
fn owner(kind: &FailureKind) -> String {
    let client = kind.client.as_ref().unwrap_or(&kind.source).clone();
    let parts = [Some(client), kind.version.clone(), kind.system.clone()];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// A report for an issue. It is the same in every language, as the words in it are.
fn report(failure: &KnownFailure) -> String {
    let kind = &failure.kind;
    let mut text = format!("### {} {}\n\n", kind.event, place(kind));
    let status = kind.status.map(|status| status.to_string());
    let frames = (!kind.frames.is_empty()).then(|| kind.frames.join(", "));
    let lines = [
        ("Reported by", Some(owner(kind))),
        ("Level", Some(kind.level.clone())),
        ("Part", Some(kind.subsystem.clone())),
        ("Route", kind.route.clone()),
        ("Status", status),
        ("Error code", kind.error_code.clone()),
        ("Error", kind.error_name.clone()),
        ("State", kind.state.clone()),
        ("Policy", kind.directive.clone()),
        ("Source code", frames),
        ("Times", Some(failure.count.to_string())),
    ];
    for (name, value) in lines {
        if let Some(value) = value {
            // Writing to a text cannot fail.
            let _ = writeln!(text, "- {name}: `{value}`");
        }
    }
    text
}

#[component]
pub(super) fn Failures() -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut known = use_signal(|| None::<Vec<KnownFailure>>);
    let mut problem = use_signal(|| None::<Failure>);
    let load = use_callback(move |()| {
        spawn(async move {
            let Some(api) = api.peek().clone() else {
                return;
            };
            problem.set(None);
            match api.known_failures().await {
                Ok(answer) => known.set(Some(answer.failures)),
                Err(failure) => {
                    known.set(None);
                    problem.set(Some(failure));
                }
            }
        });
    });
    use_hook(|| load.call(()));

    let heading = rsx! {
        Heading {
            title: texts.get("admin:failures.title"),
            hint: texts.get("admin:failures.description"),
        }
    };
    let Some(failures) = known() else {
        return rsx! {
            div { class: "space-y-4",
                {heading}
                NotYet {
                    waiting: texts.get("common:states.loading"),
                    failure: problem(),
                    onretry: load,
                }
            }
        };
    };
    let all: String = failures.iter().map(|it| report(it) + "\n").collect();
    rsx! {
        div { class: "space-y-4",
            {heading}
            div { class: "flex items-center gap-2",
                button {
                    r#type: "button",
                    class: QUIET,
                    onclick: move |_| load.call(()),
                    {texts.get("admin:failures.refresh")}
                }
                if !failures.is_empty() {
                    CopyButton { text: all, label: texts.get("admin:failures.copyAll") }
                }
            }
            if failures.is_empty() {
                div { class: "{BOX} text-sm text-txt-secondary", {texts.get("admin:failures.none")} }
            }
            div { class: "space-y-2",
                for failure in failures {
                    One { key: "{failure.kind:?}", failure }
                }
            }
        }
    }
}

#[component]
fn One(failure: KnownFailure) -> Element {
    let texts = use_texts();
    let kind = &failure.kind;
    let color = if kind.level == ERROR {
        "bg-accent-rose"
    } else {
        "bg-accent-amber"
    };
    let code = kind.error_code.clone().or_else(|| kind.state.clone());
    let last = texts.fill(
        "admin:failures.last",
        &[("when", &texts.ago(failure.last_at, now_ms()))],
    );
    rsx! {
        div { class: "{BOX} flex items-start gap-3",
            span { class: "w-2 h-2 mt-1.5 rounded-full flex-shrink-0 {color}" }
            div { class: "flex-1 min-w-0", dir: "ltr",
                div { class: "flex items-center gap-2",
                    span { class: "text-sm font-medium text-txt-primary font-mono truncate", "{kind.event}" }
                    span { class: "text-xs font-medium text-txt-secondary bg-tint/[0.06] rounded-full px-2 py-0.5 flex-shrink-0",
                        "×{failure.count}"
                    }
                }
                div { class: "text-xs text-txt-secondary font-mono mt-1 break-all",
                    {place(kind)}
                    if let Some(code) = code {
                        " {code}"
                    }
                }
                div { class: "text-xs text-txt-tertiary mt-1", "{owner(kind)} · {last}" }
            }
            CopyButton { text: report(&failure) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_what_is_known_and_leaves_out_the_rest() {
        let failure = KnownFailure {
            kind: FailureKind {
                source: "client".to_owned(),
                event: "runtime-error".to_owned(),
                subsystem: "app".to_owned(),
                level: "error".to_owned(),
                version: Some("1.19.0".to_owned()),
                client: Some("desktop".to_owned()),
                system: Some("linux-x86_64".to_owned()),
                frames: vec!["app.rs:12:3".to_owned()],
                ..FailureKind::default()
            },
            count: 3,
            first_at: 1,
            last_at: 2,
        };

        assert_eq!(
            report(&failure),
            "### runtime-error app.rs:12:3\n\n\
             - Reported by: `desktop 1.19.0 linux-x86_64`\n\
             - Level: `error`\n\
             - Part: `app`\n\
             - Source code: `app.rs:12:3`\n\
             - Times: `3`\n"
        );
    }

    #[test]
    fn a_request_is_named_by_its_route() {
        let kind = FailureKind {
            source: "server".to_owned(),
            method: Some("GET".to_owned()),
            route: Some("/api/spaces/:id".to_owned()),
            status: Some(500),
            ..FailureKind::default()
        };

        assert_eq!(place(&kind), "GET /api/spaces/:id 500");
        assert_eq!(owner(&kind), "server");
    }
}
