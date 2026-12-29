use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use dioxus::prelude::*;
use futures_util::future::join_all;
use veyvox_client::api::Failure;
use veyvox_client::time::sleep;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::{ErrorCode, Status, Visibility};

use crate::{
    account::{use_api, use_view},
    host::use_host,
    layers::Dialog,
    parts::{Avatar, Drawn},
    texts::use_texts,
    windows::{space_parts::Field, use_windows},
};

/// How long it says that the link was copied.
const COPIED: Duration = Duration::from_secs(2);
/// How long what is searched for can be.
const SEARCH_MOST: usize = 100;
const MAIN: &str = "py-2 rounded-md text-[13px] font-semibold transition-colors bg-accent-mint text-surface-base hover:bg-accent-mint/90 disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10";

/// Somebody who can be invited.
#[derive(Debug, Clone, PartialEq)]
struct Friend {
    id: UserId,
    name: String,
    username: String,
    picture: Option<String>,
    color: Option<String>,
    status: Status,
    is_inside: bool,
}

impl Friend {
    fn is_found(&self, search: &str) -> bool {
        self.name.to_lowercase().contains(search) || self.username.to_lowercase().contains(search)
    }
}

/// What became of the invite to somebody.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sent {
    Waiting,
    Done,
    Failed(&'static str),
}

/// The key of a reason that fits into a row.
fn reason(failure: &Failure) -> &'static str {
    match failure.code() {
        Some(ErrorCode::InviteInvalid) => "spaces:invite.failure.inviteInvalid",
        Some(ErrorCode::NotAFriend) => "spaces:invite.failure.notAFriend",
        Some(ErrorCode::UserNotFound) => "spaces:invite.failure.userNotFound",
        Some(ErrorCode::AlreadyMember) => "spaces:invite.failure.alreadyMember",
        Some(ErrorCode::CannotInviteSelf) => "spaces:invite.failure.cannotInviteSelf",
        Some(ErrorCode::InvalidBody) => "spaces:invite.failure.invalidBody",
        Some(ErrorCode::InvalidTarget) => "spaces:invite.failure.invalidTarget",
        _ if matches!(failure, Failure::Unreachable) => "spaces:invite.failure.unreachable",
        _ => "spaces:invite.failure.serverError",
    }
}

/// Lets people into a space: friends get an invite, everybody else needs the link.
#[component]
pub(in super::super) fn Invite(space: SpaceId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut search = use_signal(String::new);
    let mut chosen = use_signal(BTreeSet::<UserId>::new);
    let mut sent = use_signal(BTreeMap::<UserId, Sent>::new);
    let mut is_busy = use_signal(|| false);
    let code = use_resource(move || async move {
        let api = api.peek().clone()?;
        Some(api.invite_code(space).await)
    });
    let is_asked = use_view(move |world| {
        let visibility = world.space(space).map(|space| space.space.visibility);
        visibility == Some(Visibility::Request)
    });
    let friends = use_view(move |world| {
        let members = world.space(space).map(|space| &space.members);
        let friends = world.friends().map(|(user, _)| Friend {
            id: user.id,
            name: user.shown_name().to_owned(),
            username: user.username.clone(),
            picture: user.avatar.clone(),
            color: user.avatar_color.clone(),
            status: user.status,
            is_inside: members.is_some_and(|members| members.contains_key(&user.id)),
        });
        friends.collect::<Vec<_>>()
    });
    let friends = friends.unwrap_or_default();
    let selected: Vec<_> = friends
        .iter()
        .filter(|friend| chosen.read().contains(&friend.id))
        .cloned()
        .collect();

    let send = use_callback(move |to: Vec<UserId>| {
        let code = match &*code.peek() {
            Some(Some(Ok(code))) => code.clone(),
            _ => return,
        };
        let Some(api) = api.peek().clone().filter(|_| !is_busy() && !to.is_empty()) else {
            return;
        };
        is_busy.set(true);
        sent.with_mut(|sent| sent.extend(to.iter().map(|id| (*id, Sent::Waiting))));
        spawn(async move {
            let invites = to.into_iter().map(|friend| {
                let (api, code) = (&api, &code);
                async move {
                    let answer = api.invite_friend(friend, space, code.clone()).await;
                    (friend, answer.map(|_| ()))
                }
            });
            let answers = join_all(invites).await;
            let went_well = answers.iter().all(|(_, answer)| answer.is_ok());
            let answers = answers.into_iter().map(|(friend, answer)| {
                let sent =
                    answer.map_or_else(|failure| Sent::Failed(reason(&failure)), |()| Sent::Done);
                (friend, sent)
            });
            sent.with_mut(|sent| sent.extend(answers));
            is_busy.set(false);
            if went_well {
                windows.close();
            }
        });
    });
    let is_over = !sent.read().is_empty() && !is_busy();
    let failed: Vec<_> = selected
        .iter()
        .filter(|friend| matches!(sent.read().get(&friend.id), Some(Sent::Failed(_))))
        .map(|friend| friend.id)
        .collect();
    let everybody: Vec<_> = selected.iter().map(|friend| friend.id).collect();
    let words = search.read().trim().to_lowercase();
    let found: Vec<_> = friends
        .into_iter()
        .filter(|friend| friend.is_found(&words))
        .collect();
    let link = match &*code.read() {
        Some(Some(Ok(code))) => {
            let api = api.peek();
            let link = api
                .as_ref()
                .map(|api| api.origin().at(&format!("/join/{code}")));
            link.map(|link| Ok(link.to_string()))
        }
        Some(Some(Err(failure))) => Some(Err(texts.failure(failure))),
        _ => None,
    };
    let is_off = selected.is_empty() || is_busy() || !matches!(link, Some(Ok(_)));
    rsx! {
        Dialog {
            title: texts.get("spaces:invite.title"),
            onclose: move |()| windows.close(),
            div { class: "space-y-3",
                p { class: "text-[13px] text-txt-tertiary",
                    if is_asked == Some(true) {
                        {texts.get("spaces:invite.introRequest")}
                    } else {
                        {texts.get("spaces:invite.intro")}
                    }
                }
                if !is_over && !selected.is_empty() {
                    div { class: "flex gap-1.5 flex-wrap",
                        for friend in selected.clone() {
                            span {
                                key: "{friend.id}",
                                class: "flex items-center gap-1 px-2.5 py-1 rounded-full text-[12px] bg-accent-mint/15 text-accent-mint",
                                {friend.name.clone()}
                                button {
                                    r#type: "button",
                                    class: "opacity-60 hover:opacity-100 transition-opacity text-[14px] leading-none",
                                    "aria-label": texts.fill("spaces:invite.removeSelected", &[("name", &friend.name)]),
                                    onclick: move |_| {
                                        chosen.write().remove(&friend.id);
                                    },
                                    "×"
                                }
                            }
                        }
                    }
                }
                if !is_over {
                    Field {
                        text: search(),
                        name: texts.get("spaces:invite.searchPlaceholder"),
                        placeholder: texts.get("spaces:invite.searchPlaceholder"),
                        most: SEARCH_MOST,
                        class: "input-search w-full py-2 text-[14px]",
                        is_first: true,
                        onchange: move |text| search.set(text),
                    }
                }
                div { class: "max-h-[280px] overflow-y-auto scrollbar-thin space-y-[2px]",
                    if is_over {
                        for friend in selected {
                            Answered {
                                key: "{friend.id}",
                                sent: sent.read().get(&friend.id).cloned(),
                                friend,
                            }
                        }
                    } else {
                        if found.is_empty() {
                            div { class: "py-4 text-center text-txt-tertiary text-[14px]",
                                if words.is_empty() {
                                    {texts.get("spaces:invite.noFriends")}
                                } else {
                                    {texts.get("spaces:invite.noMatches")}
                                }
                            }
                        }
                        for friend in found {
                            Choice {
                                key: "{friend.id}",
                                is_chosen: chosen.read().contains(&friend.id),
                                is_off: is_busy(),
                                onpress: move |()| {
                                    let mut chosen = chosen.write();
                                    if !chosen.remove(&friend.id) {
                                        chosen.insert(friend.id);
                                    }
                                },
                                friend: friend.clone(),
                            }
                        }
                    }
                }
                if is_over {
                    div { class: "flex gap-2",
                        if !failed.is_empty() {
                            button {
                                r#type: "button",
                                class: "flex-1 {MAIN}",
                                onclick: move |_| send.call(failed.clone()),
                                {texts.get("spaces:invite.retryFailed")}
                            }
                        }
                        button {
                            r#type: "button",
                            class: "flex-1 py-2 rounded-md text-[13px] font-semibold glass-pill text-txt-primary touch:min-h-10",
                            onclick: move |_| windows.close(),
                            {texts.get("common:actions.done")}
                        }
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "w-full {MAIN}",
                        disabled: is_off,
                        onclick: move |_| send.call(everybody.clone()),
                        if is_busy() {
                            {texts.get("spaces:invite.sending")}
                        } else if everybody.is_empty() {
                            {texts.get("spaces:invite.selectFriends")}
                        } else {
                            {texts.count("spaces:invite.send", everybody.len() as u64)}
                        }
                    }
                }
                ShareLink { link }
            }
        }
    }
}

/// Who somebody is.
#[component]
fn Who(friend: Friend, hint: String, is_status_shown: bool) -> Element {
    rsx! {
        Avatar {
            picture: friend.picture,
            name: friend.name.clone(),
            id: "{friend.id}",
            color: friend.color,
            size: 30,
            status: is_status_shown.then_some(friend.status),
        }
        div { class: "flex-1 min-w-0",
            div { class: "text-[13px] font-medium text-txt-primary truncate", {friend.name} }
            div { class: "text-[11px] text-txt-tertiary truncate", {hint} }
        }
    }
}

/// A friend with what became of their invite.
#[component]
fn Answered(friend: Friend, #[props(!optional)] sent: Option<Sent>) -> Element {
    let texts = use_texts();
    let hint = format!("@{}", friend.username);
    rsx! {
        div { class: "flex items-center gap-3 px-3 py-2 rounded-[4px]",
            Who { friend, hint, is_status_shown: false }
            match sent {
                Some(Sent::Done) => rsx! {
                    span { class: "text-[12px] text-accent-mint flex-shrink-0", {texts.get("spaces:invite.status.sent")} }
                },
                Some(Sent::Failed(reason)) => rsx! {
                    span { class: "text-[12px] text-txt-danger flex-shrink-0",
                        {texts.fill("spaces:invite.status.failed", &[("reason", &texts.get(reason))])}
                    }
                },
                Some(Sent::Waiting) => rsx! {
                    span { class: "text-[12px] text-txt-tertiary flex-shrink-0", "..." }
                },
                None => rsx! {},
            }
        }
    }
}

/// A friend who can be chosen.
#[component]
fn Choice(friend: Friend, is_chosen: bool, is_off: bool, onpress: Callback<()>) -> Element {
    const CHOSEN: &str = "M5 12L10 17L19 7";
    let texts = use_texts();
    let is_inside = friend.is_inside;
    let hint = if is_inside {
        texts.get("spaces:invite.alreadyMember")
    } else {
        format!("@{}", friend.username)
    };
    let color = match (is_inside, is_chosen) {
        (true, _) => "opacity-40 cursor-not-allowed",
        (false, true) => "bg-accent-mint/[0.08]",
        (false, false) => "hover:bg-interactive-hover",
    };
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_chosen}",
            class: "w-full flex items-center gap-3 px-3 py-2 rounded-[4px] transition-colors text-left {color} touch:min-h-10",
            disabled: is_inside || is_off,
            onclick: move |_| onpress.call(()),
            Who { friend, hint, is_status_shown: true }
            if !is_inside {
                div {
                    class: "w-[18px] h-[18px] rounded flex-shrink-0 flex items-center justify-center",
                    class: if is_chosen { "bg-accent-mint" } else { "border-2 border-border-hard" },
                    if is_chosen {
                        Drawn {
                            shape: CHOSEN,
                            size: 12,
                            line: 4.0,
                            class: "text-surface-base",
                        }
                    }
                }
            }
        }
    }
}

/// The link for everybody else: on its way, there, or why it is not.
#[component]
fn ShareLink(#[props(!optional)] link: Option<Result<String, String>>) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut copies = use_signal(|| 0_u32);
    let mut is_copied = use_signal(|| false);
    // Again from the start with every copy.
    use_resource(move || async move {
        if copies() > 0 {
            is_copied.set(true);
            sleep(COPIED).await;
            is_copied.set(false);
        }
    });
    let problem = link.clone().and_then(Result::err);
    let is_waiting = link.is_none();
    let address = link.and_then(Result::ok);
    let is_off = address.is_none();
    let shown = match &address {
        Some(address) => address.clone(),
        None if is_waiting => texts.get("spaces:invite.generating"),
        None => String::new(),
    };
    rsx! {
        div { class: "pt-3 border-t border-tint/[0.06]",
            p { class: "text-[12px] text-txt-tertiary mb-2", {texts.get("spaces:invite.shareLink")} }
            if let Some(problem) = problem {
                div { class: "mb-2 text-[12px] text-txt-danger", {problem} }
            }
            div { class: "flex items-center gap-2",
                input {
                    r#type: "text",
                    "aria-label": texts.get("spaces:invite.shareLink"),
                    value: "{shown}",
                    readonly: true,
                    class: "input-embedded flex-1 min-w-0 font-mono text-xs px-2 py-1.5",
                }
                button {
                    r#type: "button",
                    class: "glass-pill px-3 py-1.5 text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                    class: if is_copied() { "text-accent-mint" } else { "text-txt-primary" },
                    disabled: is_off,
                    onclick: move |_| {
                        if let Some(address) = &address {
                            host.copy(address.clone());
                            copies += 1;
                        }
                    },
                    if is_copied() {
                        {texts.get("common:actions.copied")}
                    } else {
                        {texts.get("common:actions.copy")}
                    }
                }
            }
        }
    }
}
