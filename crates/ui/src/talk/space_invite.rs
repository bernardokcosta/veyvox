//! An invitation into a space that a friend sent.

use dioxus::prelude::*;
use veyvox_client::api::{Api, Failure};
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{ErrorCode, SpaceSnapshot, Visibility};

use crate::{
    account::{Account, use_view},
    parts::{Avatar, Family},
    people::use_people,
    texts::use_texts,
};

/// What the server says about the invitation now. Until then it is shown as it was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Unknown,
    Good { members: i64, is_by_request: bool },
    Gone,
}

/// What came of asking to be let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Sent,
    /// One had asked before.
    Waiting,
}

/// What the card offers after somebody tried to come in.
#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    /// They are in it.
    In,
    Asked(Request),
    /// The code lets nobody in, but one can ask.
    OnlyByRequest,
    /// One cannot ask, but the code may let them in.
    OnlyByCode,
    Failed(Failure),
}

impl Outcome {
    fn of_failure(failure: Failure) -> Self {
        let code = match &failure {
            Failure::Refused(refusal) => refusal.code,
            _ => None,
        };
        match code {
            Some(ErrorCode::AlreadyMember) => Self::In,
            Some(ErrorCode::JoinRequestPending) => Self::Asked(Request::Waiting),
            Some(ErrorCode::JoinRequestRequired) => Self::OnlyByRequest,
            Some(ErrorCode::SpaceNotRequestable) => Self::OnlyByCode,
            _ => Self::Failed(failure),
        }
    }
}

async fn join(api: &Api, code: &str) -> Outcome {
    match api.join_space(code).await {
        Ok(_) => Outcome::In,
        Err(failure) => Outcome::of_failure(failure),
    }
}

async fn ask(api: &Api, space: SpaceId) -> Outcome {
    match api.ask_to_join(space, None).await {
        Ok(_) => Outcome::Asked(Request::Sent),
        Err(failure) => Outcome::of_failure(failure),
    }
}

#[component]
pub(super) fn SpaceInvite(
    sender: String,
    space: SpaceId,
    code: String,
    snapshot: SpaceSnapshot,
) -> Element {
    let texts = use_texts();
    let people = use_people();
    let account: Account = use_context();
    let is_member = use_view(move |world| world.space(space).is_some()).unwrap_or_default();
    let mut now = use_signal(|| Now::Unknown);
    // What the server said to a try counts more than what it said before.
    let mut by_request = use_signal(|| None::<bool>);
    let mut request = use_signal(|| None::<Request>);
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);

    let asked_code = code.clone();
    use_future(move || {
        let code = asked_code.clone();
        async move {
            let Some(api) = account.peek().clone() else {
                return;
            };
            // One into a space of another server is not known here. The address in the
            // message says nothing: this one can have more than one.
            now.set(match api.invite_preview(&code).await {
                // A code can lead to another space by now.
                Ok(it) if it.space_id == space => Now::Good {
                    members: it.member_count,
                    is_by_request: it.visibility == Visibility::Request,
                },
                _ => Now::Gone,
            });
        }
    });

    let (members, is_by_request) = match now() {
        Now::Good {
            members,
            is_by_request,
        } => (members, is_by_request),
        Now::Unknown | Now::Gone => (i64::from(snapshot.member_count), false),
    };
    let is_gone = now() == Now::Gone;
    let is_by_request = by_request().unwrap_or(is_by_request) && !is_member;
    let enter = move |_| {
        if is_member {
            people.go_to_space(space);
            return;
        }
        let Some(api) = account.peek().clone() else {
            return;
        };
        let code = code.clone();
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            let mut outcome = if is_by_request {
                ask(&api, space).await
            } else {
                join(&api, &code).await
            };
            if outcome == Outcome::OnlyByCode {
                by_request.set(Some(false));
                outcome = join(&api, &code).await;
            }
            match outcome {
                Outcome::In => people.go_to_space(space),
                Outcome::Asked(it) => {
                    by_request.set(Some(true));
                    request.set(Some(it));
                }
                // Asking takes a second click.
                Outcome::OnlyByRequest => by_request.set(Some(true)),
                Outcome::OnlyByCode => problem.set(Some(texts.get("chat:invite.joinFailed"))),
                Outcome::Failed(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    };
    let label = match (is_by_request, is_busy()) {
        (true, true) => "chat:invite.sendingRequest",
        (true, false) => "chat:invite.askToJoin",
        (false, true) => "chat:invite.joining",
        (false, false) => "chat:invite.join",
    };
    let count = texts.count(
        "chat:invite.memberCount",
        u64::try_from(members).unwrap_or_default(),
    );
    let place = match snapshot.instance_name.as_str() {
        "" => count,
        name => format!("{count} · {name}"),
    };
    let pill = "glass-pill px-3 py-1 text-[12px] flex-shrink-0";
    rsx! {
        div { class: "px-4",
            div {
                class: "my-1.5 max-w-md rounded-lg border border-tint/[0.06] bg-surface-channel overflow-hidden",
                class: if is_gone { "opacity-50" },
                div { class: "px-3 py-1 text-[11px] text-txt-tertiary border-b border-tint/[0.06]",
                    {texts.fill("chat:invite.sentBy", &[("name", &sender)])}
                }
                div { class: "flex items-center gap-3 p-3",
                    Avatar {
                        picture: snapshot.icon,
                        name: snapshot.space_name.clone(),
                        id: space.to_string(),
                        color: snapshot.avatar_color,
                        size: 48,
                        family: Family::Space,
                    }
                    div { class: "flex-1 min-w-0",
                        div { class: "text-[14px] font-semibold text-txt-primary truncate", {snapshot.space_name} }
                        div { class: "text-[12px] text-txt-tertiary truncate",
                            {place}
                            if now() == Now::Unknown {
                                span {
                                    "aria-hidden": "true",
                                    class: "ml-1 inline-block h-1.5 w-1.5 rounded-full bg-txt-tertiary animate-pulse",
                                }
                            }
                        }
                    }
                    if is_gone {
                        span { class: "{pill} text-txt-tertiary", {texts.get("chat:invite.revoked")} }
                    } else if let Some(request) = request() {
                        span { role: "status", class: "{pill} text-accent-mint",
                            {texts.get(match request {
                                Request::Sent => "chat:invite.requestSent",
                                Request::Waiting => "chat:invite.requestPending",
                            })}
                        }
                    } else {
                        button {
                            r#type: "button",
                            class: "px-4 py-1.5 rounded-md text-[13px] font-medium bg-accent-mint text-surface-base hover:bg-accent-mint/90 disabled:opacity-50 flex-shrink-0 touch:min-h-10",
                            disabled: is_busy(),
                            onclick: enter,
                            {texts.get(label)}
                        }
                    }
                }
                if is_by_request && !is_gone {
                    div { class: "px-3 pb-2 text-[12px] text-txt-tertiary",
                        {texts.get(if request().is_some() { "chat:invite.requestReview" } else { "chat:invite.requestNotice" })}
                    }
                }
                if let Some(problem) = problem() {
                    div { class: "px-3 pb-2 text-[12px] text-txt-danger", {problem} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use rstest::rstest;
    use veyvox_client::api::Refusal;

    use super::*;

    fn refused(code: ErrorCode) -> Failure {
        Failure::Refused(Refusal {
            status: 403,
            code: Some(code),
            details: BTreeMap::default(),
            retry_after: None,
        })
    }

    #[rstest]
    #[case::already_in_it(ErrorCode::AlreadyMember, Outcome::In)]
    #[case::asked_before(ErrorCode::JoinRequestPending, Outcome::Asked(Request::Waiting))]
    #[case::has_to_ask(ErrorCode::JoinRequestRequired, Outcome::OnlyByRequest)]
    #[case::cannot_ask(ErrorCode::SpaceNotRequestable, Outcome::OnlyByCode)]
    fn a_refusal_says_how_else_to_come_in(#[case] code: ErrorCode, #[case] outcome: Outcome) {
        assert_eq!(Outcome::of_failure(refused(code)), outcome);
    }

    #[test]
    fn any_other_refusal_is_told() {
        let failure = Failure::Unreachable;
        assert_eq!(
            Outcome::of_failure(failure.clone()),
            Outcome::Failed(failure)
        );
    }
}
