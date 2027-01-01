//! Everybody in a space: their roles, and taking them out of it.

mod add_bot;
mod row;

use dioxus::prelude::*;
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};

use self::{add_bot::AddBot, row::MemberRow};
use crate::{
    account::use_view,
    desk::use_desk,
    layers::{Confirm, Danger},
    texts::use_texts,
    windows::space_parts::{Failed, PageTitle, SmallTitle},
};

/// What takes somebody out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    /// They can come back.
    Kick,
    /// They cannot.
    Ban,
}

/// The page with everybody.
#[component]
pub(super) fn Members(space: SpaceId) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let mut open = use_signal(|| None::<UserId>);
    let mut problem = use_signal(|| None::<String>);
    let mut removing = use_signal(|| None::<(Removal, UserId, String)>);
    let mut is_busy = use_signal(|| false);
    let mut is_adding = use_signal(|| false);
    let known = use_view(move |world| {
        let space = world.space(space)?;
        let members: Vec<UserId> = space.members.keys().copied().collect();
        let can_add_bots = space.my_permissions.contains(Permissions::MANAGE_SPACE);
        Some((members, can_add_bots))
    });
    let (members, can_add_bots) = known.flatten().unwrap_or_default();
    let mut remove = move |(removal, id): (Removal, UserId)| {
        let Some(api) = desk.account.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            let answer = match removal {
                Removal::Kick => api.remove_member(space, id).await,
                Removal::Ban => api.ban(space, id, None).await,
            };
            if let Err(failure) = answer {
                problem.set(Some(texts.failure(&failure)));
            }
            is_busy.set(false);
            removing.set(None);
        });
    };
    let total = texts.number(members.len() as u64);
    rsx! {
        div { class: "space-y-5",
            div {
                PageTitle { text: texts.get("common:labels.members") }
                p { class: "text-xs text-txt-tertiary mt-1", {texts.get("spaces:settings.members.description")} }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            div {
                div { class: "flex items-end justify-between gap-3 mb-2",
                    SmallTitle {
                        text: texts.fill("spaces:settings.members.listHeading", &[("total", &total)]),
                        gap: "",
                    }
                    if can_add_bots {
                        button {
                            r#type: "button",
                            class: "btn btn-small btn-quiet flex-shrink-0",
                            onclick: move |_| is_adding.set(true),
                            {texts.get("spaces:settings.members.botInvite.button")}
                        }
                    }
                }
                div { class: "card p-2",
                    div { class: "space-y-0.5",
                        for id in members {
                            MemberRow {
                                key: "{id}",
                                space,
                                id,
                                is_open: open() == Some(id),
                                onopen: move |is_open: bool| open.set(is_open.then_some(id)),
                                onremove: move |asked| removing.set(Some(asked)),
                                onproblem: move |text| problem.set(text),
                            }
                        }
                    }
                }
            }
        }
        if is_adding() {
            AddBot { space, onclose: move |()| is_adding.set(false) }
        }
        if let Some((removal, id, name)) = removing() {
            {
                let (title, text, label, danger) = match removal {
                    Removal::Ban => {
                        (
                            "spaces:settings.members.confirm.banTitle",
                            "spaces:settings.members.confirm.banDescription",
                            "spaces:settings.members.ban",
                            Danger::High,
                        )
                    }
                    Removal::Kick => {
                        (
                            "spaces:settings.members.confirm.kickTitle",
                            "spaces:settings.members.confirm.kickDescription",
                            "spaces:settings.members.kick",
                            Danger::Some,
                        )
                    }
                };
                rsx! {
                    Confirm {
                        title: texts.fill(title, &[("name", &name)]),
                        label: texts.get(label),
                        danger,
                        is_busy: is_busy(),
                        onconfirm: move |()| remove((removal, id)),
                        onclose: move |()| removing.set(None),
                        {texts.get(text)}
                    }
                }
            }
        }
    }
}
