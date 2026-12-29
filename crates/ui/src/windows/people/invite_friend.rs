use std::collections::BTreeMap;

use dioxus::prelude::*;
use veyvox_client::api::{Api, Failure};
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::ErrorCode;

use crate::{
    account::use_view,
    layers::Dialog,
    parts::{Avatar, Family},
    people::use_people,
    texts::{Texts, use_texts},
};

/// How far an invitation is.
#[derive(Debug, Clone, PartialEq)]
enum Sending {
    Underway,
    Sent,
    Failed(String),
}

/// Why it was not sent, short enough for a row.
fn reason(failure: &Failure, texts: Texts) -> String {
    let Failure::Refused(refusal) = failure else {
        return texts.get("spaces:invite.failure.unreachable");
    };
    texts.get(match refusal.code {
        Some(ErrorCode::InviteInvalid) => "spaces:invite.failure.inviteInvalid",
        Some(ErrorCode::NotAFriend) => "spaces:invite.failure.notAFriend",
        Some(ErrorCode::UserNotFound) => "spaces:invite.failure.userNotFound",
        Some(ErrorCode::AlreadyMember) => "spaces:invite.failure.alreadyMember",
        Some(ErrorCode::CannotInviteSelf) => "spaces:invite.failure.cannotInviteSelf",
        Some(ErrorCode::InvalidBody) => "spaces:invite.failure.invalidBody",
        Some(ErrorCode::InvalidTarget) => "spaces:invite.failure.invalidTarget",
        _ => "spaces:invite.failure.serverError",
    })
}

/// The code is made only now, so that opening the list costs nothing.
async fn invite(api: &Api, friend: UserId, space: SpaceId, texts: Texts) -> Sending {
    let code = match api.invite_code(space).await {
        Ok(code) => code,
        // Somebody who may not invite is told so.
        Err(failure) => return Sending::Failed(texts.failure(&failure)),
    };
    match api.invite_friend(friend, space, code).await {
        Ok(_) => Sending::Sent,
        Err(failure) => Sending::Failed(reason(&failure, texts)),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Offered {
    id: SpaceId,
    name: String,
    icon: Option<String>,
    color: Option<String>,
}

/// Invites a friend into a space.
#[component]
pub(in super::super) fn InviteFriend(user: UserId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut sendings = use_signal(BTreeMap::<SpaceId, Sending>::new);
    let shown = use_view(move |world| {
        let name = world.person(user).map(|it| it.shown_name().to_owned());
        let spaces: Vec<Offered> = world
            .spaces()
            .map(|space| Offered {
                id: space.space.id,
                name: space.space.name.clone(),
                icon: space.space.icon.clone(),
                color: space.space.avatar_color.clone(),
            })
            .collect();
        (name.unwrap_or_default(), spaces)
    });
    let (name, spaces) = shown.unwrap_or_default();
    let is_busy = sendings
        .read()
        .values()
        .any(|sending| *sending == Sending::Underway);
    let send = move |space: SpaceId| {
        let Some(api) = people.desk.account.peek().clone() else {
            return;
        };
        sendings.write().insert(space, Sending::Underway);
        spawn(async move {
            let sending = invite(&api, user, space, texts).await;
            sendings.write().insert(space, sending);
        });
    };
    rsx! {
        Dialog {
            title: texts.fill("spaces:inviteFriend.title", &[("name", &name)]),
            onclose: move |()| people.windows.close(),
            div { class: "space-y-3",
                p { class: "text-[13px] text-txt-tertiary", {texts.get("spaces:inviteFriend.intro")} }
                div { class: "max-h-[320px] overflow-y-auto space-y-[2px]",
                    if spaces.is_empty() {
                        div { class: "py-4 text-center text-txt-tertiary text-[14px]",
                            {texts.get("spaces:inviteFriend.noSpaces")}
                        }
                    }
                    for space in spaces {
                        Row {
                            key: "{space.id}",
                            sending: sendings.read().get(&space.id).cloned(),
                            is_busy,
                            space,
                            onpick: move |space| {
                                let mut send = send;
                                send(space);
                            },
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Row(
    space: Offered,
    #[props(!optional)] sending: Option<Sending>,
    is_busy: bool,
    onpick: Callback<SpaceId>,
) -> Element {
    let texts = use_texts();
    let id = space.id;
    let is_sent = sending == Some(Sending::Sent);
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-3 py-2 rounded-[4px] transition-colors text-left touch:min-h-10",
            class: if is_sent { "opacity-50 cursor-default" } else { "hover:bg-interactive-hover disabled:opacity-50 disabled:cursor-not-allowed" },
            disabled: is_busy || is_sent,
            onclick: move |_| onpick.call(id),
            Avatar {
                picture: space.icon,
                name: space.name.clone(),
                id: id.to_string(),
                color: space.color,
                size: 30,
                family: Family::Space,
            }
            div { class: "flex-1 min-w-0",
                div { class: "text-[13px] font-medium text-txt-primary truncate", {space.name} }
                if let Some(Sending::Failed(reason)) = &sending {
                    div { class: "text-[11px] text-txt-danger truncate", {reason.clone()} }
                }
            }
            if sending == Some(Sending::Underway) {
                span { class: "text-[12px] text-txt-tertiary flex-shrink-0", "..." }
            }
            if is_sent {
                span { class: "text-[12px] text-accent-mint flex-shrink-0", {texts.get("spaces:invite.status.sent")} }
            }
        }
    }
}
