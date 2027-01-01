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
    parts::{
        Avatar, Check, Icon,
        shapes::{CLOSE, SEARCH},
    },
    texts::use_texts,
    windows::{
        space_parts::{Failed, Field, Pane, SmallTitle},
        use_windows,
    },
};

/// How long it says that the link was copied.
const COPIED: Duration = Duration::from_secs(2);
/// How long what is searched for can be.
const SEARCH_MOST: usize = 100;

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

/// Those who can be invited come first.
fn in_order(mut friends: Vec<Friend>) -> Vec<Friend> {
    friends.sort_by_key(|friend| friend.is_inside);
    friends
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
        in_order(friends.collect())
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
            is_bare: true,
            onclose: move |()| windows.close(),
            Pane {
                buttons: rsx! {
                    button {
                        r#type: "button",
                        class: "btn btn-quiet",
                        onclick: move |_| windows.close(),
                        {texts.get(if is_over { "common:actions.done" } else { "common:actions.cancel" })}
                    }
                    if !is_over {
                        button {
                            r#type: "button",
                            class: "btn btn-primary",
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
                    } else if !failed.is_empty() {
                        button {
                            r#type: "button",
                            class: "btn btn-primary",
                            onclick: move |_| send.call(failed.clone()),
                            {texts.get("spaces:invite.retryFailed")}
                        }
                    }
                },
                p { class: "text-[13px] text-txt-secondary",
                    if is_asked == Some(true) {
                        {texts.get("spaces:invite.introRequest")}
                    } else {
                        {texts.get("spaces:invite.intro")}
                    }
                }
                div { class: "space-y-2",
                    if !is_over {
                        div { class: "relative",
                            Field {
                                text: search(),
                                name: texts.get("spaces:invite.searchPlaceholder"),
                                placeholder: texts.get("spaces:invite.searchPlaceholder"),
                                most: SEARCH_MOST,
                                class: "input-search block w-full pl-9",
                                is_first: true,
                                onchange: move |text| search.set(text),
                            }
                            div { class: "absolute inset-y-0 left-3 flex items-center text-txt-tertiary pointer-events-none",
                                Icon { shape: SEARCH, size: 16 }
                            }
                        }
                        if !selected.is_empty() {
                            div { class: "flex gap-1.5 flex-wrap",
                                for friend in selected.clone() {
                                    Chosen {
                                        key: "{friend.id}",
                                        name: friend.name,
                                        onremove: move |()| {
                                            chosen.write().remove(&friend.id);
                                        },
                                    }
                                }
                            }
                        }
                    }
                    div { class: "card p-1.5 max-h-[280px] overflow-y-auto scrollbar-thin space-y-0.5",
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
                                div { class: "py-6 text-center text-txt-tertiary text-sm",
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
                }
                ShareLink { link }
            }
        }
    }
}

/// Somebody who gets an invite, and the way to change one's mind.
#[component]
fn Chosen(name: String, onremove: Callback<()>) -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "tag bg-accent-primary/15 text-txt-primary max-w-full",
            span { class: "truncate", {name.clone()} }
            button {
                r#type: "button",
                class: "text-txt-tertiary hover:text-txt-primary transition-colors touch-hit",
                "aria-label": texts.fill("spaces:invite.removeSelected", &[("name", &name)]),
                onclick: move |_| onremove.call(()),
                Icon { shape: CLOSE, size: 12 }
            }
        }
    }
}

/// Who somebody is.
#[component]
fn Who(friend: Friend, #[props(into)] hint: Option<String>, is_status_shown: bool) -> Element {
    rsx! {
        Avatar {
            picture: friend.picture,
            name: friend.name.clone(),
            id: "{friend.id}",
            color: friend.color,
            size: 32,
            status: is_status_shown.then_some(friend.status),
        }
        div { class: "flex-1 min-w-0",
            div { class: "text-sm font-medium text-txt-primary truncate", {friend.name} }
            if let Some(hint) = hint {
                div { class: "text-xs text-txt-tertiary truncate", {hint} }
            }
        }
    }
}

/// A friend with what became of their invite.
#[component]
fn Answered(friend: Friend, #[props(!optional)] sent: Option<Sent>) -> Element {
    let texts = use_texts();
    let hint = format!("@{}", friend.username);
    rsx! {
        div { class: "flex items-center gap-3 px-2 py-1.5 rounded-lg",
            Who { friend, hint, is_status_shown: false }
            match sent {
                Some(Sent::Done) => rsx! {
                    span { class: "tag tag-good flex-shrink-0", {texts.get("spaces:invite.status.sent")} }
                },
                Some(Sent::Failed(reason)) => rsx! {
                    span { class: "tag tag-danger flex-shrink-0",
                        {texts.fill("spaces:invite.status.failed", &[("reason", &texts.get(reason))])}
                    }
                },
                Some(Sent::Waiting) => rsx! {
                    span { class: "text-xs text-txt-tertiary flex-shrink-0", "..." }
                },
                None => rsx! {},
            }
        }
    }
}

/// A friend who can be chosen.
#[component]
fn Choice(friend: Friend, is_chosen: bool, is_off: bool, onpress: Callback<()>) -> Element {
    let texts = use_texts();
    let is_inside = friend.is_inside;
    let name = friend.name.clone();
    let hint = (!is_inside).then(|| format!("@{}", friend.username));
    let color = match (is_inside, is_chosen) {
        (true, _) => "opacity-60 cursor-default",
        (false, true) => "bg-accent-primary/15 cursor-pointer",
        (false, false) => "hover:bg-interactive-hover cursor-pointer",
    };
    rsx! {
        div {
            class: "flex items-center gap-3 px-2 py-1.5 rounded-lg transition-colors {color} touch:min-h-11",
            onclick: move |_| {
                if !is_inside && !is_off {
                    onpress.call(());
                }
            },
            Who { friend, hint, is_status_shown: true }
            if is_inside {
                span { class: "tag tag-plain flex-shrink-0", {texts.get("spaces:invite.alreadyMember")} }
            } else {
                Check {
                    is_on: is_chosen,
                    is_off_limits: is_off,
                    name,
                    size: 18,
                    onchange: move |_| onpress.call(()),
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
        div {
            SmallTitle { text: texts.get("spaces:invite.shareLink") }
            if let Some(problem) = problem {
                div { class: "mb-2", Failed { text: problem } }
            }
            div { class: "panel flex items-center gap-2 p-1.5 pl-3",
                input {
                    r#type: "text",
                    "aria-label": texts.get("spaces:invite.shareLink"),
                    value: "{shown}",
                    readonly: true,
                    class: "input-embedded flex-1 min-w-0 font-mono text-xs",
                }
                button {
                    r#type: "button",
                    class: "btn btn-small flex-shrink-0",
                    class: if is_copied() { "tag-good" } else { "btn-quiet" },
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

#[cfg(test)]
mod tests {
    use super::*;

    fn friend(name: &str, is_inside: bool) -> Friend {
        Friend {
            id: UserId::new(1),
            name: name.to_owned(),
            username: name.to_lowercase(),
            picture: None,
            color: None,
            status: Status::Online,
            is_inside,
        }
    }

    #[test]
    fn whoever_can_be_invited_comes_first() {
        let friends = vec![
            friend("Ana", true),
            friend("Bia", false),
            friend("Caio", true),
            friend("Davi", false),
        ];
        let names: Vec<_> = in_order(friends)
            .into_iter()
            .map(|friend| friend.name)
            .collect();
        assert_eq!(names, ["Bia", "Davi", "Ana", "Caio"]);
    }
}
