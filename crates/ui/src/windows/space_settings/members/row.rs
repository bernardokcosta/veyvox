use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Role, ServerEvent, User, spaces::ChangeMember};

use super::Removal;
use crate::{
    account::use_view,
    app::use_is_light,
    desk::use_desk,
    parts::{Avatar, BotBadge, Check, Drawn, Icon, readable, shapes::LOCK},
    texts::use_texts,
    windows::space_parts::{Choice, Given, given_roles, had, lock_reason, lock_reasons},
};

/// Somebody, and what one may do with them.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a right or a sign of its own, and any of them can be there"
)]
struct Shown {
    person: User,
    roles: Vec<Given>,
    is_owner: bool,
    can_change_roles: bool,
    can_kick: bool,
    can_ban: bool,
}

fn shown(world: &World, id: SpaceId, user: UserId) -> Option<Shown> {
    let space = world.space(id)?;
    let is_below = world.outranks(space, user);
    Some(Shown {
        person: world.person(user)?.clone(),
        roles: given_roles(world, id, user),
        is_owner: space.space.owner_id == user,
        can_change_roles: world.can_change_roles_of(space, user),
        can_kick: is_below && space.my_permissions.contains(Permissions::KICK_MEMBERS),
        can_ban: is_below && space.my_permissions.contains(Permissions::BAN_MEMBERS),
    })
}

/// Somebody in a space. Open, it shows the roles to give them.
#[component]
pub(super) fn MemberRow(
    space: SpaceId,
    id: UserId,
    is_open: bool,
    onopen: Callback<bool>,
    onremove: Callback<(Removal, UserId, String)>,
    onproblem: Callback<Option<String>>,
) -> Element {
    const MORE: &str = "M9 5l7 7-7 7";
    let texts = use_texts();
    let Some(shown) = use_view(move |world| shown(world, space, id)).flatten() else {
        return rsx! {};
    };
    let can_open = shown.can_change_roles;
    let is_open = is_open && can_open;
    let name = shown.person.shown_name().to_owned();
    let had = shown.roles.iter().filter(|given| given.has_it);
    let roles: Vec<_> = had.map(|given| given.role.clone()).collect();
    let removals = [
        (shown.can_ban, Removal::Ban, "spaces:settings.members.ban"),
        (
            shown.can_kick,
            Removal::Kick,
            "spaces:settings.members.kick",
        ),
    ];
    rsx! {
        div {
            div {
                class: "flex items-center justify-between p-2 rounded transition-colors",
                class: if can_open { "cursor-pointer hover:bg-interactive-hover" },
                class: if is_open { "bg-interactive-hover" },
                onclick: move |_| {
                    if can_open {
                        onopen.call(!is_open);
                    }
                },
                div { class: "flex items-center gap-2 min-w-0",
                    Avatar {
                        picture: shown.person.avatar.clone(),
                        name: name.clone(),
                        id: "{id}",
                        color: shown.person.avatar_color.clone(),
                        size: 32,
                        status: Some(shown.person.status),
                    }
                    div { class: "min-w-0",
                        div { class: "text-sm font-medium flex items-center gap-1.5 min-w-0",
                            span { class: "truncate", {name.clone()} }
                            if shown.person.is_bot {
                                BotBadge {}
                            }
                        }
                        div { class: "flex items-center gap-1 flex-wrap",
                            if shown.is_owner {
                                span { class: "text-[10px] px-1.5 py-0.5 rounded bg-accent-rose/20 text-txt-danger font-medium",
                                    {texts.get("spaces:settings.members.owner")}
                                }
                            }
                            if !shown.is_owner && roles.is_empty() {
                                span { class: "text-[10px] text-txt-tertiary", {texts.get("spaces:settings.members.noRoles")} }
                            }
                            for role in roles {
                                RoleBadge { key: "{role.id}", role }
                            }
                        }
                    }
                }
                div { class: "flex items-center gap-1 flex-shrink-0",
                    for (is_there , removal , label) in removals {
                        if is_there {
                            button {
                                key: "{label}",
                                r#type: "button",
                                class: "px-2 py-1 text-xs text-txt-danger hover:bg-accent-rose/10 rounded transition-colors touch:min-h-10",
                                onclick: {
                                    let name = name.clone();
                                    move |event: MouseEvent| {
                                        event.stop_propagation();
                                        onremove.call((removal, id, name.clone()));
                                    }
                                },
                                {texts.get(label)}
                            }
                        }
                    }
                    if can_open {
                        Drawn {
                            shape: MORE,
                            size: 16,
                            class: if is_open { "text-txt-tertiary transition-transform rotate-90" } else { "text-txt-tertiary transition-transform" },
                        }
                    }
                }
            }
            if is_open {
                RoleChecks {
                    space,
                    id,
                    roles: shown.roles,
                    ondone: move |()| onopen.call(false),
                    onproblem,
                }
            }
        }
    }
}

#[component]
fn RoleBadge(role: Role) -> Element {
    let is_light = use_is_light();
    let color = readable(&role.color, is_light());
    rsx! {
        span {
            class: "text-[10px] px-1.5 py-0.5 rounded font-medium",
            style: "background-color:{role.color}20;color:{color}",
            {role.name}
        }
    }
}

/// Gives somebody roles, and takes them.
#[component]
fn RoleChecks(
    space: SpaceId,
    id: UserId,
    roles: Vec<Given>,
    ondone: Callback<()>,
    onproblem: Callback<Option<String>>,
) -> Element {
    /// Roles nobody chose a colour for: they look like everything else.
    const PLAIN: &str = "#9ca3af";
    let texts = use_texts();
    let is_light = use_is_light();
    let desk = use_desk();
    let mut choice = use_signal(Choice::default);
    let mut is_busy = use_signal(|| false);
    let now = had(&roles);
    let reasons = lock_reasons(&roles);
    let save = move |_| {
        let chosen = choice.peek().roles();
        let api = desk.account.peek().clone().filter(|_| !is_busy());
        let (Some(api), Some(role_ids)) = (api, chosen) else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            let change = ChangeMember {
                role_ids: Some(role_ids),
                ..ChangeMember::default()
            };
            let answer = api.change_member(space, id, &change).await;
            is_busy.set(false);
            match answer {
                Ok(member) => {
                    desk.change(|world| {
                        world.apply(ServerEvent::MemberUpdated {
                            space_id: space,
                            member,
                        })
                    });
                    onproblem.call(None);
                    ondone.call(());
                }
                Err(failure) => onproblem.call(Some(texts.failure(&failure))),
            }
        });
    };
    let row = move |given: Given| {
        let is_locked = given.lock.is_some();
        let role = given.role.id;
        let now = now.clone();
        let mut switch = move || {
            if !is_locked {
                choice.write().switch(now.clone(), role);
            }
        };
        let mut press = switch.clone();
        let color = Some(&given.role.color).filter(|color| *color != PLAIN);
        let color = color.map(|color| format!("color:{}", readable(color, is_light())));
        rsx! {
            div {
                key: "{role}",
                title: given.lock.map(|lock| texts.get(lock_reason(lock))),
                class: "flex items-center gap-2",
                class: if is_locked { "cursor-default opacity-50" } else { "cursor-pointer" },
                onclick: move |_| switch(),
                Check {
                    is_on: choice.read().has(&given),
                    is_off_limits: is_locked,
                    name: given.role.name.clone(),
                    size: 14,
                    onchange: move |_| press(),
                }
                span { class: "text-xs font-medium", style: color, {given.role.name} }
            }
        }
    };
    rsx! {
        div { class: "mt-1 mb-1 ml-10 space-y-1",
            for given in roles {
                {row.clone()(given)}
            }
            if !reasons.is_empty() {
                div { class: "flex items-start gap-2 pt-1 text-[12px] leading-snug text-txt-tertiary",
                    Icon { shape: LOCK, size: 12, class: "flex-shrink-0 mt-[2px]" }
                    div {
                        for reason in reasons {
                            div { key: "{reason}", {texts.get(reason)} }
                        }
                    }
                }
            }
            if choice.read().roles().is_some() {
                div { class: "flex items-center gap-2 mt-1.5",
                    button {
                        r#type: "button",
                        class: "px-2 py-0.5 text-xs bg-accent-primary hover:bg-accent-primary/80 text-white rounded transition-colors touch:min-h-10",
                        disabled: is_busy(),
                        onclick: save,
                        {texts.get("common:actions.save")}
                    }
                    button {
                        r#type: "button",
                        class: "px-2 py-0.5 text-xs text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10",
                        onclick: move |_| choice.set(Choice::default()),
                        {texts.get("common:actions.cancel")}
                    }
                }
            }
        }
    }
}
